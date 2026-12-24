// The JavaScript side of an Artery Worker. It runs a Blood module built with
// `--target wasm32-unknown-unknown --emit cdylib` that exports `artery_handle(req: [u8]) -> u32`
// (and, from the CLI's glue, `artery_route`) and imports `env.artery_*` (artery_host/host.blood).
// The module gets a request's method, URL and (for routes that read it) body; its headers stay
// here, and the module asks for one when it reads it (artery_req_header, synchronous), as do
// `request.cf` values (artery_req_cf).
// Each request gets an instance to itself; the instance goes back to a small pool afterwards.
// Imports that wait on the Worker (KV, D1, R2, fetch) are JSPI-suspending, so a route that may
// wait runs the export through WebAssembly.promising; one known not to wait calls it directly.
// Costs measured on Cloudflare and workerd are in DESIGN.md ("The Worker side").

const enc = new TextEncoder();
const dec = new TextDecoder();
const POOL_MAX = 16;
// SPORTSLINE (H-POOL): pooled instances measured at 2-3 MB under load; one past 6 MB is dropped,
// so a full pool (16) stays under ~96 MB of the isolate's 128 MB.
const MEMORY_MAX = 6 * 1024 * 1024;
const WARM_TIMES = 1;
const SYNC_AFTER = 2;
const NEVER_SYNC = -1;
const NEEDS_JSPI = new Error("artery: this request waits on the Worker; running it again under JSPI");
const RETRY = Symbol("retry under JSPI");
const EMPTY = new Uint8Array(0);
const NO_HEADERS = [];
const HANDLE_MAX = 0x7fffffff;
const WARM_HEADERS = [["accept", "*/*"], ["accept-encoding", "gzip, br"], ["cf-connecting-ip", "192.0.2.1"], ["cf-ray", "0000000000000000"], ["host", "artery.invalid"], ["user-agent", "artery-warm-up"]];

// The request, in artery/wire.blood's format, written straight into the instance's memory: one
// allocation sized for the worst case (3 UTF-8 bytes per UTF-16 unit), every string encoded in
// place, then `handle`, the number the module asks for headers by. Answers [pointer, allocated
// size, used size]. This runs on every request, mostly in isolates whose JavaScript isn't
// optimized yet, so it avoids small allocations.
function writeRequest(exports, method, url, headers, body, handle) {
  const hs = [];
  let size = 20 + 3 * (method.length + url.length) + body.length;
  for (const [k, v] of headers) { hs.push(k, v); size += 8 + 3 * (k.length + v.length); }
  const p = exports.blood_alloc(size, 16) >>> 0;
  if (!p) throw new Error("blood_alloc failed");
  const buf = exports.memory.buffer;
  const bytes = new Uint8Array(buf, p, size);
  const view = new DataView(buf, p, size);
  let at = 0;
  const str = (s) => {
    const n = s.length ? enc.encodeInto(s, bytes.subarray(at + 4)).written : 0;
    view.setUint32(at, n, true);
    at += 4 + n;
  };
  str(method);
  str(url);
  view.setUint32(at, hs.length / 2, true); at += 4;
  for (let i = 0; i < hs.length; i++) str(hs[i]);
  view.setUint32(at, body.length, true); at += 4;
  if (body.length) { bytes.set(body, at); at += body.length; }
  view.setUint32(at, handle, true); at += 4;
  return [p, size, at];
}

// Strings, each u32 length + UTF-8, written into the instance's memory (a Durable Object call:
// binding, name, id, op, args). Answers [pointer, allocated size, used size].
function writeStrings(exports, parts) {
  let size = 0;
  for (const s of parts) size += 4 + 3 * s.length;
  const p = exports.blood_alloc(size || 4, 16) >>> 0;
  if (!p) throw new Error("blood_alloc failed");
  const bytes = new Uint8Array(exports.memory.buffer, p, size || 4);
  const view = new DataView(exports.memory.buffer, p, size || 4);
  let at = 0;
  for (const s of parts) {
    const n = s.length ? enc.encodeInto(s, bytes.subarray(at + 4)).written : 0;
    view.setUint32(at, n, true);
    at += 4 + n;
  }
  return [p, size || 4, at];
}

// A growing little-endian byte writer for what imports hand back to the module: one buffer
// instead of a small array per field.
class Out {
  constructor(n = 256) { this.b = new Uint8Array(n); this.v = new DataView(this.b.buffer); this.n = 0; }
  room(k) {
    if (this.n + k <= this.b.length) return;
    const b = new Uint8Array(Math.max(this.b.length * 2, this.n + k));
    b.set(this.b.subarray(0, this.n));
    this.b = b;
    this.v = new DataView(b.buffer);
  }
  u8(x) { this.room(1); this.b[this.n++] = x; return this; }
  u32(x) { this.room(4); this.v.setUint32(this.n, x, true); this.n += 4; return this; }
  i64(x) { this.room(8); this.v.setBigInt64(this.n, BigInt(x), true); this.n += 8; return this; }
  u64(x) { this.room(8); this.v.setBigUint64(this.n, BigInt(x), true); this.n += 8; return this; }
  f64(x) { this.room(8); this.v.setFloat64(this.n, x, true); this.n += 8; return this; }
  // Length-prefixed bytes or text.
  bytes(x) { this.u32(x.length); this.room(x.length); this.b.set(x, this.n); this.n += x.length; return this; }
  str(s) {
    this.room(4 + 3 * s.length);
    const w = s.length ? enc.encodeInto(s, this.b.subarray(this.n + 4)).written : 0;
    this.v.setUint32(this.n, w, true);
    this.n += 4 + w;
    return this;
  }
  done() { return this.b.subarray(0, this.n); }
}

// D1 values (artery/d1.blood): tag byte, then 1 i64 / 2 f64 / 3 text / 4 blob payloads.
function decodeValues(b) {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let at = 0;
  const n = v.getUint32(at, true); at += 4;
  const out = [];
  for (let i = 0; i < n; i++) {
    const tag = b[at++];
    if (tag === 0) out.push(null);
    else if (tag === 1) { out.push(Number(v.getBigInt64(at, true))); at += 8; }
    else if (tag === 2) { out.push(v.getFloat64(at, true)); at += 8; }
    else {
      const len = v.getUint32(at, true); at += 4;
      const bytes = b.slice(at, at + len); at += len;
      out.push(tag === 3 ? dec.decode(bytes) : bytes);
    }
  }
  return out;
}

function encodeValue(o, x) {
  if (x === null || x === undefined) o.u8(0);
  else if (typeof x === "bigint" || (typeof x === "number" && Number.isInteger(x))) o.u8(1).i64(x);
  else if (typeof x === "number") o.u8(2).f64(x);
  else if (typeof x === "string") o.u8(3).str(x);
  else o.u8(4).bytes(x instanceof ArrayBuffer ? new Uint8Array(x) : new Uint8Array(x.buffer ?? x, x.byteOffset ?? 0, x.byteLength ?? x.length));
}

function encodeRows(columns, rows) {
  const o = new Out();
  o.u32(columns.length);
  for (const c of columns) o.str(c);
  o.u32(rows.length);
  for (const r of rows) for (const x of r) encodeValue(o, x);
  return o.done();
}

const encodeRun = (changes, last) => new Out(16).u64(changes).i64(last).done();

// R2 object info (artery/r2.blood): key, etag, content type, size (u64), uploaded (u64 ms).
function encodeInfo(o, x) {
  return o.str(x.key).str(x.etag ?? "").str(x.httpMetadata?.contentType ?? "application/octet-stream").u64(x.size ?? 0).u64(x.uploaded ? x.uploaded.getTime() : 0);
}

// R2 serve (artery.r2_serve_marker): the module answered with a marker instead of a body; the
// object streams from R2 into the response without passing through the module. R2 handles
// If-None-Match etc. (onlyIf) and Range from the request's own headers, as cgull's shim does.
async function serveR2(request, out, env) {
  const headers = new Headers(out.headers);
  const bucket = headers.get("x-artery-r2-bucket"), key = decodeURIComponent(headers.get("x-artery-r2-key") ?? "");
  headers.delete("x-artery-r2-bucket");
  headers.delete("x-artery-r2-key");
  const b = env?.[bucket];
  if (!b || typeof b.head !== "function") {
    console.error(`artery: no R2 bucket bound as ${bucket}`);
    return new Response("Internal Server Error\n", { status: 500 });
  }
  let obj;
  try {
    obj = await b.get(key, { onlyIf: request.headers, range: request.headers });
  } catch (e) {
    const msg = String(e?.message ?? e);
    if (/range/i.test(msg)) {
      const h = await b.head(key).catch(() => null);
      return new Response(null, { status: 416, headers: h ? { "Content-Range": `bytes */${h.size}` } : {} });
    }
    console.error(`artery: R2 ${bucket} get ${key}: ${msg}`);
    return new Response("Internal Server Error\n", { status: 500 });
  }
  if (!obj) return new Response("Not Found\n", { status: 404, headers: { "Content-Type": "text/plain; charset=utf-8" } });
  obj.writeHttpMetadata(headers);
  headers.set("ETag", obj.httpEtag);
  headers.set("Accept-Ranges", "bytes");
  if (!("body" in obj) || !obj.body) return new Response(null, { status: 304, headers });
  let status = 200;
  // A range that starts past the end is 416 (Miniflare clamps it instead of refusing).
  const asked = /^\s*bytes=\s*(\d+)\s*-/.exec(request.headers.get("range") ?? "");
  if (asked && Number(asked[1]) >= obj.size) {
    obj.body.cancel?.();
    return new Response(null, { status: 416, headers: { "Content-Range": `bytes */${obj.size}` } });
  }
  if (obj.range && request.headers.has("range")) {
    const offset = obj.range.offset ?? (obj.range.suffix != null ? Math.max(0, obj.size - obj.range.suffix) : 0);
    const length = obj.range.length ?? (obj.range.suffix != null ? Math.min(obj.range.suffix, obj.size) : obj.size - offset);
    status = 206;
    headers.set("Content-Range", `bytes ${offset}-${offset + length - 1}/${obj.size}`);
    headers.set("Content-Length", String(length));
  } else {
    headers.set("Content-Length", String(obj.size));
  }
  if (request.method === "HEAD") { obj.body.cancel?.(); return new Response(null, { status, headers }); }
  return new Response(obj.body, { status, headers });
}

// The request format of artery/wire.blood, for outgoing fetches.
function decodeRequest(b) {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let at = 0;
  const bytes = () => { const n = v.getUint32(at, true); at += 4; const s = b.slice(at, at + n); at += n; return s; };
  const str = () => dec.decode(bytes());
  const method = str(), url = str();
  const n = v.getUint32(at, true); at += 4;
  const headers = [];
  for (let i = 0; i < n; i++) headers.push([str(), str()]);
  return { method, url, headers, body: bytes() };
}

// `request.cf[name]` as the module reads it: a string as it is (so "UNK" stays "UNK"), a finite
// number or a boolean as String() writes it, anything else (missing, null, an object or array,
// no `cf` at all) null. Only the object's own keys count, so "toString" finds nothing.
export function cfText(cf, name) {
  if (cf === null || typeof cf !== "object" || !Object.prototype.hasOwnProperty.call(cf, name)) return null;
  const v = cf[name];
  if (typeof v === "string") return v;
  if (typeof v === "boolean" || (typeof v === "number" && Number.isFinite(v))) return String(v);
  return null;
}

// SPORTSLINE: one outgoing fetch, answered as artery/fetch.blood's response bytes.
// SPORTSLINE, parity only (SL_PARITY_ALARMS=manual): the clock the objects read for the
// current tick, and the objects touched (for the actors' dump). Inert in production.
let PARITY_NOW = 0;
const PARITY_OBJECTS = new Set();
const PARITY_PUBLISHES = [];

const b64enc = (u8) => { let s = ""; for (let i = 0; i < u8.length; i += 32768) s += String.fromCharCode(...u8.subarray(i, i + 32768)); return btoa(s); };
const b64dec = (t) => Uint8Array.from(atob(t), (c) => c.charCodeAt(0));

// Parity runs only: with SL_FETCH_PROXY set (local wrangler vars), every fetch is answered by
// parity/worker/fixture-proxy.mjs from the same sandbox recordings native slserver reads; an
// unrecorded URL fails as the parity oracle's fetch does offline. Unset in production.
// SPORTSLINE: the test-only write guard (exceptions.md S-WRITES-TEST-ONLY). A write to Kalshi or
// to ESPN Fantasy's write host goes out only from the deployed Worker (SL_LIVE_WRITES=1, set in
// production's config alone) or to the parity proxy's sandboxes; anywhere else it is refused.
const WRITE_HOSTS = ["api.elections.kalshi.com", "demo-api.kalshi.co", "lm-api-writes.fantasy.espn.com"];
function writeAllowed(r, env) {
  if ((r.method ?? "GET").toUpperCase() === "GET") return true;
  let host = "";
  try { host = new URL(r.url).hostname; } catch { return false; }
  if (!WRITE_HOSTS.includes(host)) return true;
  return env?.SL_LIVE_WRITES === "1" || Boolean(env?.SL_FETCH_PROXY);
}

async function slFetchOne(r, proxy) {
  // SPORTSLINE: x-sl-timeout-ms (set by slworker, never sent) is the request's timeout, as
  // production's AbortSignal.timeout; a timeout reports as "TimeoutError: …".
  const tix = r.headers.findIndex(([k]) => k.toLowerCase() === "x-sl-timeout-ms");
  const timeoutMs = tix >= 0 ? Number(r.headers[tix][1]) : 0;
  if (tix >= 0) r.headers.splice(tix, 1);
  if (proxy) {
    const ans = await globalThis.fetch(proxy, { method: "POST", body: JSON.stringify({ url: r.url, method: r.method, headers: r.headers, body: b64enc(r.body) }) });
    const j = await ans.json();
    if (j.offline) throw new TypeError(j.message ?? `fetch failed (offline: ${j.url})`);
    const lines = j.headers.map(([k, v]) => `${k}: ${v}\n`).join("");
    return new Out().u32(j.status).str(lines).bytes(b64dec(j.body)).done();
  }
  let res;
  try {
    res = await globalThis.fetch(r.url, { method: r.method, headers: r.headers, body: r.body.length ? r.body : undefined, redirect: "manual", ...(timeoutMs > 0 ? { signal: AbortSignal.timeout(timeoutMs) } : {}) });
  } catch (e) {
    if (e?.name === "TimeoutError") throw new Error(`TimeoutError: ${e.message}`);
    throw e;
  }
  const lines = [...res.headers].map(([k, v]) => `${k}: ${v}\n`).join("");
  return new Out().u32(res.status).str(lines).bytes(new Uint8Array(await res.arrayBuffer())).done();
}

export function blood(module, options = {}) {
  const pool = [];
  let isolateState = EMPTY; // SPORTSLINE: H-ISOLATE-STATE
  const reuse = options.pool !== false;

  function instantiate() {
    const ctx = { env: null, exec: null, pending: null, out: null, warming: false, sync: false, io: 0, req: null, reqId: 0, object: null, reply: null };
    let inst;
    // An import that waits on the Worker. Under a sync run (no JSPI) it refuses before doing
    // anything, so the request can be run again under JSPI without having started any I/O.
    const io = (fn) => new WebAssembly.Suspending((...args) => {
      if (ctx.sync) throw NEEDS_JSPI;
      ctx.io++;
      return fn(...args);
    });
    const mem = () => new Uint8Array(inst.exports.memory.buffer);
    const read = (p, n) => mem().slice(p >>> 0, (p >>> 0) + (n >>> 0));
    const view = (p, n) => new Uint8Array(inst.exports.memory.buffer, p >>> 0, n >>> 0);
    const text = (p, n) => (n >>> 0 ? dec.decode(view(p, n)) : "");
    const hold = (s) => { ctx.pending = typeof s === "string" ? enc.encode(s) : s; return ctx.pending.length; };
    const kv = (name) => {
      const ns = ctx.env?.[name];
      return ns && typeof ns.get === "function" && typeof ns.put === "function" ? ns : null;
    };
    const failKv = (name, err) => { hold(err ? String(err) : `no KV namespace bound as ${name}`); return -2; };
    const r2 = (name) => {
      const b = ctx.env?.[name];
      return b && typeof b.head === "function" && typeof b.put === "function" ? b : null;
    };
    // The request being served, if `h` is its handle: a Request kept from an earlier request
    // (the instance serves many) finds nothing.
    const current = (h) => (ctx.reqId !== 0 && (h >>> 0) === ctx.reqId ? ctx.req : null);
    const failR2 = (name, err) => { hold(err ? String(err) : `no R2 bucket bound as ${name}`); return -2; };
    const imports = { env: {
      artery_kv_get: io(async (bp, bn, kp, kn) => {
        const name = text(bp, bn), ns = kv(name);
        if (!ns) return failKv(name);
        try {
          const v = await ns.get(text(kp, kn));
          return v === null ? -1 : hold(v);
        } catch (e) { return failKv(name, e); }
      }),
      artery_kv_put: io(async (bp, bn, kp, kn, vp, vn, ttl, exp) => {
        const name = text(bp, bn), ns = kv(name);
        if (!ns) return failKv(name);
        const opts = {};
        if (ttl >>> 0) opts.expirationTtl = ttl >>> 0;
        if (exp >>> 0) opts.expiration = exp >>> 0;
        try { await ns.put(text(kp, kn), text(vp, vn), opts); return 0; } catch (e) { return failKv(name, e); }
      }),
      artery_kv_delete: io(async (bp, bn, kp, kn) => {
        const name = text(bp, bn), ns = kv(name);
        if (!ns) return failKv(name);
        try { await ns.delete(text(kp, kn)); return 0; } catch (e) { return failKv(name, e); }
      }),
      // A page: complete (u8), cursor, key count, keys.
      artery_kv_list: io(async (bp, bn, pp, pn, cp, cn, limit) => {
        const name = text(bp, bn), ns = kv(name);
        if (!ns) return failKv(name);
        const opts = {};
        const prefix = text(pp, pn), cursor = text(cp, cn);
        if (prefix) opts.prefix = prefix;
        if (cursor) opts.cursor = cursor;
        if (limit >>> 0) opts.limit = limit >>> 0;
        try {
          const r = await ns.list(opts);
          const o = new Out().u8(r.list_complete ? 1 : 0).str(r.cursor ?? "").u32(r.keys.length);
          for (const k of r.keys) o.str(k.name);
          return hold(o.done());
        } catch (e) { return failKv(name, e); }
      }),
      artery_var: (np, nn) => {
        const v = ctx.env?.[text(np, nn)];
        return typeof v === "string" ? hold(v) : -1;
      },
      artery_d1: io(async (bp, bn, sp, sn, pp, pn, rows) => {
        const name = text(bp, bn), db = ctx.env?.[name];
        if (!db || typeof db.prepare !== "function") { hold(`no D1 database bound as ${name}`); return -2; }
        try {
          const stmt = db.prepare(text(sp, sn)).bind(...decodeValues(view(pp, pn)));
          // SPORTSLINE (H-D1-TX): inside a transaction, writes queue for one atomic batch; a
          // read first sends what's queued (so it sees its own writes, in order).
          if (ctx.d1tx && !rows) { ctx.d1tx.push(stmt); return hold(encodeRun(0, 0)); }
          if (ctx.d1tx && ctx.d1tx.length) {
            // That splits the transaction in two batches: no longer atomic as production's one
            // `db.batch` is. Every transaction slserver opens on D1 is writes only, so this is a
            // bug: refused in parity runs (the suites show where), logged in production.
            const msg = `[d1] a read inside a transaction would send ${ctx.d1tx.length} queued write(s) early (not atomic): ${text(sp, sn).slice(0, 120)}`;
            if (ctx.env?.SL_PARITY_ALARMS === "manual") throw new Error(msg);
            console.error(msg);
            const q = ctx.d1tx; ctx.d1tx = []; await db.batch(q);
          }
          if (rows) {
            const r = await stmt.raw({ columnNames: true });
            return hold(encodeRows(r[0] ?? [], r.slice(1)));
          }
          const r = await stmt.run();
          return hold(encodeRun(r.meta?.changes ?? 0, r.meta?.last_row_id ?? 0));
        } catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      artery_fetch: io(async (rp, rn) => {
        try {
          const r = decodeRequest(read(rp, rn));
          const res = await globalThis.fetch(r.url, { method: r.method, headers: r.headers, body: r.body.length ? r.body : undefined });
          const lines = [...res.headers].map(([k, v]) => `${k}: ${v}\n`).join("");
          return hold(new Out().u32(res.status).str(lines).bytes(new Uint8Array(await res.arrayBuffer())).done());
        } catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      artery_r2_get: io(async (bp, bn, kp, kn) => {
        const name = text(bp, bn), b = r2(name);
        if (!b) return failR2(name);
        try {
          const o = await b.get(text(kp, kn));
          if (o === null) return -1;
          return hold(encodeInfo(new Out(), o).bytes(new Uint8Array(await o.arrayBuffer())).done());
        } catch (e) { return failR2(name, e); }
      }),
      artery_r2_head: io(async (bp, bn, kp, kn) => {
        const name = text(bp, bn), b = r2(name);
        if (!b) return failR2(name);
        try {
          const o = await b.head(text(kp, kn));
          return o === null ? -1 : hold(encodeInfo(new Out(), o).done());
        } catch (e) { return failR2(name, e); }
      }),
      artery_r2_put: io(async (bp, bn, kp, kn, vp, vn, cp, cn) => {
        const name = text(bp, bn), b = r2(name);
        if (!b) return failR2(name);
        try {
          const o = await b.put(text(kp, kn), read(vp, vn), { httpMetadata: { contentType: text(cp, cn) } });
          return hold(encodeInfo(new Out(), o).done());
        } catch (e) { return failR2(name, e); }
      }),
      artery_r2_delete: io(async (bp, bn, kp, kn) => {
        const name = text(bp, bn), b = r2(name);
        if (!b) return failR2(name);
        try { await b.delete(text(kp, kn)); return 0; } catch (e) { return failR2(name, e); }
      }),
      // A page: truncated (u8), cursor, object count, infos, prefix count, prefixes.
      artery_r2_list: io(async (bp, bn, pp, pn, cp, cn, dp, dn, limit) => {
        const name = text(bp, bn), b = r2(name);
        if (!b) return failR2(name);
        const opts = { include: ["httpMetadata"] };
        const prefix = text(pp, pn), cursor = text(cp, cn), delimiter = text(dp, dn);
        if (prefix) opts.prefix = prefix;
        if (cursor) opts.cursor = cursor;
        if (delimiter) opts.delimiter = delimiter;
        if (limit >>> 0) opts.limit = limit >>> 0;
        try {
          const r = await b.list(opts);
          const prefixes = r.delimitedPrefixes ?? [];
          const o = new Out().u8(r.truncated ? 1 : 0).str(r.truncated ? r.cursor ?? "" : "").u32(r.objects.length);
          for (const x of r.objects) encodeInfo(o, x);
          o.u32(prefixes.length);
          for (const x of prefixes) o.str(x);
          return hold(o.done());
        } catch (e) { return failR2(name, e); }
      }),
      artery_pending: () => (ctx.pending ? ctx.pending.length : 0),
      artery_take: (p, n) => {
        if (!ctx.pending) return 0;
        const len = Math.min(n >>> 0, ctx.pending.length);
        mem().set(ctx.pending.subarray(0, len), p >>> 0);
        ctx.pending = null;
        return len;
      },
      // Headers as [name, value] pairs, straight into the Response; the body is copied out,
      // since the instance's memory is reused.
      artery_respond: (status, hp, hn, bp, bn) => {
        const buf = inst.exports.memory.buffer;
        const lines = hn ? dec.decode(new Uint8Array(buf, hp >>> 0, hn >>> 0)) : "";
        const headers = [];
        let r2 = false, ws = false;
        let at = 0;
        while (at < lines.length) {
          let end = lines.indexOf("\n", at);
          if (end < 0) end = lines.length;
          const i = lines.indexOf(": ", at);
          if (i > at && i < end) {
            const name = lines.slice(at, i);
            if (name.length === 18 && name.toLowerCase() === "x-artery-r2-bucket") r2 = true;
            else if (name.length === 19 && name.toLowerCase() === "x-artery-ws-binding") ws = true;
            headers.push([name, lines.slice(i + 2, end)]);
          }
          at = end + 1;
        }
        const n = bn >>> 0;
        ctx.out = { status, headers, r2, ws, body: n ? new Uint8Array(buf).slice(bp >>> 0, (bp >>> 0) + n) : null };
      },
      artery_log: (level, p, n) => { if (!ctx.warming) (level ? console.error : console.log)(text(p, n)); },
      artery_req_header: (h, np, nn) => {
        const r = current(h);
        if (!r) return -1;
        try {
          const v = r.headers.get(text(np, nn));
          return v === null ? -1 : hold(v);
        } catch { return -1; }
      },
      artery_req_cf: (h, np, nn) => {
        const r = current(h);
        if (!r) return -1;
        try {
          const v = cfText(r.cf, text(np, nn));
          return v === null ? -1 : hold(v);
        } catch { return -1; }
      },
      artery_req_headers: (h) => {
        const r = current(h);
        if (!r) return -1;
        let lines = "";
        for (const [k, v] of r.headers) lines += `${k}: ${v}\n`;
        return hold(lines);
      },
      // A call to a Durable Object, through its binding (or ctx.exports): RPC to the class's
      // artery() method, which answers [ok, JSON text or reason].
      artery_do_call: io(async (bp, bn, np, nn, ip, in_, op, on, ap, an) => {
        const binding = text(bp, bn), name = text(np, nn), id = text(ip, in_);
        const ns = namespace(ctx.env, ctx.object?.state?.exports ?? ctx.exec?.exports, binding);
        if (!ns) { hold(`no Durable Object namespace bound as ${binding}`); return -2; }
        try {
          const stub = id ? ns.get(ns.idFromString(id)) : ns.get(ns.idFromName(name));
          // SPORTSLINE (H-DO-RPC-COMPAT): production's method by name, with its arguments as
          // values, so a Blood caller reaches a JavaScript object and back during a gradual deployment.
          const method = options.methods?.[binding]?.[text(op, on)];
          if (method) {
            const raw = text(ap, an);
            const args = raw === "" ? [] : raw.split("\n").map((a) => JSON.parse(a));
            const v = await stub[method](...args);
            return hold(v === undefined ? "" : JSON.stringify(v));
          }
          const [ok, out] = await stub.artery(text(op, on), text(ap, an), name);
          if (!ok) { hold(out); return -2; }
          return hold(out);
        } catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      // The object's own storage: SQLite-backed, so ctx.storage.kv and ctx.storage.sql are
      // synchronous and these need no JSPI.
      artery_st_get: (wp, wn, kp, kn) => {
        const st = storage(ctx, text(wp, wn));
        if (typeof st === "string") { hold(st); return -2; }
        try {
          const v = st.kv.get(text(kp, kn));
          return v === undefined || v === null ? -1 : hold(typeof v === "string" ? v : JSON.stringify(v));
        } catch (e) { hold(String(e?.message ?? e)); return -2; }
      },
      artery_st_put: (wp, wn, kp, kn, vp, vn) => {
        const st = storage(ctx, text(wp, wn));
        if (typeof st === "string") { hold(st); return -2; }
        try { st.kv.put(text(kp, kn), text(vp, vn)); return 0; } catch (e) { hold(String(e?.message ?? e)); return -2; }
      },
      artery_st_delete: (wp, wn, kp, kn) => {
        const st = storage(ctx, text(wp, wn));
        if (typeof st === "string") { hold(st); return -2; }
        try { return st.kv.delete(text(kp, kn)) ? 1 : 0; } catch (e) { hold(String(e?.message ?? e)); return -2; }
      },
      // count, then key and value each.
      artery_st_list: (wp, wn, pp, pn, sp, sn, limit) => {
        const st = storage(ctx, text(wp, wn));
        if (typeof st === "string") { hold(st); return -2; }
        try {
          const opts = {};
          const prefix = text(pp, pn), start = text(sp, sn);
          if (prefix) opts.prefix = prefix;
          if (start) opts.start = start;
          if (limit >>> 0) opts.limit = limit >>> 0;
          const items = [...st.kv.list(opts)];
          const o = new Out().u32(items.length);
          for (const [k, v] of items) o.str(k).str(typeof v === "string" ? v : JSON.stringify(v));
          return hold(o.done());
        } catch (e) { hold(String(e?.message ?? e)); return -2; }
      },
      artery_st_sql: (wp, wn, qp, qn, pp, pn, rows) => {
        const st = storage(ctx, text(wp, wn));
        if (typeof st === "string") { hold(st); return -2; }
        try {
          const cur = st.sql.exec(text(qp, qn), ...decodeValues(view(pp, pn)));
          if (rows) return hold(encodeRows(cur.columnNames, [...cur.raw()]));
          [...cur.raw()];
          const last = st.sql.exec("SELECT last_insert_rowid()").raw().next().value?.[0] ?? 0;
          return hold(encodeRun(cur.rowsWritten ?? 0, last));
        } catch (e) { hold(String(e?.message ?? e)); return -2; }
      },
      artery_st_alarm_set: io(async (wp, wn, ms, relative) => {
        const st = storage(ctx, text(wp, wn));
        if (typeof st === "string") { hold(st); return -2; }
        try { await st.setAlarm(Number(ms) + (relative ? Date.now() : 0)); return 0; } catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      artery_st_alarm_get: io(async (wp, wn) => {
        const st = storage(ctx, text(wp, wn));
        if (typeof st === "string") { hold(st); return -2; }
        try { const t = await st.getAlarm(); return t === null || t === undefined ? -1 : hold(String(Math.trunc(t))); } catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      artery_st_alarm_delete: io(async (wp, wn) => {
        const st = storage(ctx, text(wp, wn));
        if (typeof st === "string") { hold(st); return -2; }
        try { await st.deleteAlarm(); return 0; } catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      // The object's hibernatable WebSockets, found by the tag each was accepted with.
      artery_ws_send: (wp, wn, sp, sn, tp, tn) => {
        const st = self(ctx, text(wp, wn));
        if (typeof st === "string") { hold(st); return -2; }
        const ws = st.getWebSockets(text(sp, sn))[0];
        if (!ws) { hold(`socket ${text(sp, sn)} isn't open on this object`); return -2; }
        try { ws.send(text(tp, tn)); return 0; } catch (e) { hold(String(e?.message ?? e)); return -2; }
      },
      artery_ws_list: (wp, wn) => {
        const st = self(ctx, text(wp, wn));
        if (typeof st === "string") { hold(st); return -2; }
        try {
          const ids = [];
          for (const ws of st.getWebSockets()) {
            if (ws.readyState !== 1) continue;
            const a = ws.deserializeAttachment();
            if (a?.sid) ids.push(a.sid);
          }
          return ids.length ? hold(ids.join("\n")) : 0;
        } catch (e) { hold(String(e?.message ?? e)); return -2; }
      },
      artery_ws_close: (wp, wn, sp, sn, code, rp, rn) => {
        const st = self(ctx, text(wp, wn));
        if (typeof st === "string") { hold(st); return -2; }
        const ws = st.getWebSockets(text(sp, sn))[0];
        if (!ws) return 0;
        try { ws.close(code >>> 0 || 1000, text(rp, rn)); return 0; } catch (e) { hold(String(e?.message ?? e)); return -2; }
      },
      artery_object_reply: (ok, p, n) => { ctx.reply = [ok === 1, text(p, n)]; },
      // SPORTSLINE: the Worker's clock (Blood's wasm32 std.sys.Clock.Live reads 0) and entropy
      // for std.sys.Random.Live (wasm32 std imports getentropy; Web Crypto fills it).
      // Parity runs only (worker/.dev.vars): the world's clock.
      sl_now_ms: () => (PARITY_NOW || (ctx.env?.SL_FIXED_NOW ? Number(ctx.env.SL_FIXED_NOW) : Date.now())),
      // SPORTSLINE: outgoing fetch for http.Client.Worker (H-FETCH). Redirects are the client's
      // own (manual), as Blood's pkg/http and production's logo proxy handle them. sl_fetch_all
      // runs a batch at once (http.Client.execute_all). Answers through sl_take.
      sl_fetch: io(async (rp, rn) => {
        try {
          const req = decodeRequest(read(rp, rn));
          if (!writeAllowed(req, ctx.env)) throw new Error(`writes are disabled outside production (${new URL(req.url).hostname})`);
          return hold(await slFetchOne(req, ctx.env?.SL_FETCH_PROXY));
        }
        catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      sl_fetch_all: io(async (rp, rn) => {
        const b = read(rp, rn), v = new DataView(b.buffer, b.byteOffset, b.byteLength);
        const n = v.getUint32(0, true), reqs = [];
        let at = 4;
        for (let i = 0; i < n; i++) { const len = v.getUint32(at, true); at += 4; reqs.push(decodeRequest(b.subarray(at, at + len))); at += len; }
        const results = await Promise.all(reqs.map((r) => (writeAllowed(r, ctx.env) ? slFetchOne(r, ctx.env?.SL_FETCH_PROXY) : Promise.reject(new Error("writes are disabled outside production"))).then((x) => [1, x], (e) => [0, enc.encode(String(e?.message ?? e))])));
        const o = new Out();
        o.u32(results.length);
        for (const [ok, bytes] of results) o.u8(ok).bytes(bytes);
        return hold(o.done());
      }),
      // SPORTSLINE: a fetch whose body stays here, read in pieces (http.Client.open/read_body).
      // Answers status + header lines (artery's response format, empty body), then the slot as u32.
      sl_fetch_open: io(async (rp, rn) => {
        try {
          const r = decodeRequest(read(rp, rn));
          if (!writeAllowed(r, ctx.env)) throw new Error(`writes are disabled outside production (${new URL(r.url).hostname})`);
          const full = await slFetchOne(r, ctx.env?.SL_FETCH_PROXY);
          const v = new DataView(full.buffer, full.byteOffset, full.byteLength);
          const hl = v.getUint32(4, true), bodyAt = 8 + hl, bl = v.getUint32(bodyAt, true);
          ctx.bodies ??= [];
          ctx.bodies.push({ bytes: full.slice(bodyAt + 4, bodyAt + 4 + bl), at: 0 });
          const head = new Out().u32(v.getUint32(0, true)).bytes(full.subarray(8, 8 + hl)).bytes(EMPTY).u32(ctx.bodies.length - 1).done();
          return hold(head);
        } catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      // Up to `max` bytes of a slot's body (0: all that's left); answers a done byte, then the bytes.
      sl_body_read: (slot, max) => {
        const b = ctx.bodies?.[slot >>> 0];
        if (!b) return -1;
        const end = (max >>> 0) === 0 ? b.bytes.length : Math.min(b.bytes.length, b.at + (max >>> 0));
        const out = new Uint8Array(1 + end - b.at);
        out[0] = end >= b.bytes.length ? 1 : 0;
        out.set(b.bytes.subarray(b.at, end), 1);
        b.at = end;
        return hold(out);
      },
      sl_body_close: (slot) => { if (ctx.bodies?.[slot >>> 0]) ctx.bodies[slot >>> 0] = null; return 0; },
      // SPORTSLINE: per-isolate state (H-ISOLATE-STATE): what production keeps in an isolate's
      // JavaScript globals (Better Auth's memory rate limiter, ESPN's pro schedule cache,
      // openGame's recent syncs). Blood loads it at a request's start and saves it at its end.
      sl_state_get: () => (isolateState.length ? hold(isolateState) : -1),
      sl_state_put: (p, n) => { isolateState = read(p, n); return 0; },
      // SPORTSLINE: the running object's own storage, by production's API (H-DO-COMPAT): values
      // stored as JSON.parse(Blood's text), read back as JSON.stringify (structured values, as
      // production's classes keep them).
      sl_st_get: io(async (kp, kn) => {
        try { const v = await ctx.object.state.storage.get(text(kp, kn)); return v === undefined ? -1 : hold(JSON.stringify(v)); }
        catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      sl_st_put: io(async (kp, kn, vp, vn) => {
        try { await ctx.object.state.storage.put(text(kp, kn), JSON.parse(text(vp, vn))); return 0; }
        catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      sl_st_delete: io(async (kp, kn) => {
        try { await ctx.object.state.storage.delete(text(kp, kn)); return 0; }
        catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      sl_st_list: io(async (pp, pn) => {
        try {
          const m = await ctx.object.state.storage.list({ prefix: text(pp, pn) });
          return hold(JSON.stringify([...m].map(([k, v]) => ({ k, v: JSON.stringify(v) }))));
        } catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      // Alarms are the runtime's; parity runs (SL_PARITY_ALARMS=manual) keep them in storage
      // (`__sl_alarm`) so none fires on its own, and the parity driver fires them.
      sl_st_alarm_get: io(async () => {
        const st = ctx.object.state.storage;
        const a = ctx.env?.SL_PARITY_ALARMS === "manual" ? (await st.get("__sl_alarm")) ?? null : await st.getAlarm();
        return a === null ? -1 : a;
      }),
      sl_st_alarm_set: io(async (ms) => {
        try { const st = ctx.object.state.storage; if (ctx.env?.SL_PARITY_ALARMS === "manual") await st.put("__sl_alarm", ms); else await st.setAlarm(ms); return 0; }
        catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      sl_st_alarm_delete: io(async () => {
        try { const st = ctx.object.state.storage; if (ctx.env?.SL_PARITY_ALARMS === "manual") await st.delete("__sl_alarm"); else await st.deleteAlarm(); return 0; }
        catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      // SPORTSLINE (H-D1-TX): D1's only atomic unit is a batch. begin opens a queue of writes;
      // commit sends it as one batch; rollback drops what hasn't been sent.
      sl_d1_begin: () => { ctx.d1tx = []; return 0; },
      sl_d1_commit: io(async (bp, bn) => {
        const q = ctx.d1tx ?? []; ctx.d1tx = null;
        if (!q.length) return 0;
        try { await ctx.env[text(bp, bn)].batch(q); return 0; } catch (e) { hold(String(e?.message ?? e)); return -2; }
      }),
      sl_d1_rollback: () => { ctx.d1tx = null; return 0; },
      sl_pending: () => (ctx.pending ? ctx.pending.length : 0),
      sl_take: (p, n) => {
        if (!ctx.pending) return 0;
        const len = Math.min(n >>> 0, ctx.pending.length);
        mem().set(ctx.pending.subarray(0, len), p >>> 0);
        ctx.pending = null;
        return len;
      },
      // SPORTSLINE: std.sys.Clock.sleep on the Worker (Sources' retry backoff), as production's setTimeout.
      sl_sleep: io(async (ms) => { await new Promise((r) => setTimeout(r, Math.max(0, Number(ms)))); return 0; }),
      sl_log: (level, p, n) => { if (!ctx.warming) (level ? console.error : console.log)(text(p, n).replace(/\n$/, "")); },
      getentropy: (p, n) => {
        for (let at = 0; at < (n >>> 0); at += 65536) crypto.getRandomValues(view((p >>> 0) + at, Math.min(65536, (n >>> 0) - at)));
        return 0;
      },
    }};
    inst = new WebAssembly.Instance(module, imports);
    inst.exports.__wasm_call_ctors?.();
    const ex = inst.exports;
    return {
      inst, ctx, handle: WebAssembly.promising(ex.artery_handle), sync: ex.artery_handle, route: ex.artery_route ?? null,
      object: ex.artery_object ? WebAssembly.promising(ex.artery_object) : null,
    };
  }

  // A Durable Object namespace by binding name: env.NAME, else ctx.exports.<Class> (a Worker's
  // own classes need no binding).
  const classes = options.objects ?? {};
  function namespace(env, ex, binding) {
    const ns = env?.[binding];
    if (ns && typeof ns.idFromName === "function") return ns;
    const cls = classes[binding];
    const alt = cls ? ex?.[cls] : null;
    return alt && typeof alt.idFromName === "function" ? alt : null;
  }

  // The running object's state, if `who` ("binding\nname\nid") is that object; else why not.
  function self(ctx, who) {
    const o = ctx.object;
    if (!o) return "a Durable Object's storage and sockets are only reachable inside it (in its class's layer)";
    const [binding, name, id] = who.split("\n");
    const same = binding === o.binding && (id ? id === o.id : name === o.name || (!name && !id));
    if (!same) return `this is ${o.binding}/${o.name || o.id}; it can't reach ${binding}/${name || id}'s storage or sockets`;
    return o.state;
  }
  function storage(ctx, who) {
    const st = self(ctx, who);
    return typeof st === "string" ? st : st.storage;
  }

  // Each request served gets a handle, the number its artery.Request looks headers up by.
  let lastHandle = 0;
  const nextHandle = () => (lastHandle = lastHandle >= HANDLE_MAX ? 1 : lastHandle + 1);

  // Blood leaves its last trap at __blood_last_trap_ptr():
  // { i32 kind, i32 expr_id, ptr fn_name_or_id, i32 fn_len } (pkg/ui/web/js/trap.js).
  function trapMessage(inst) {
    try {
      const p = inst.exports.__blood_last_trap_ptr?.() >>> 0;
      const buf = inst.exports.memory.buffer;
      if (!p || p + 16 > buf.byteLength) return "";
      const v = new DataView(buf, p, 16);
      const kind = v.getUint32(0, true), expr = v.getUint32(4, true);
      const fnPtr = v.getUint32(8, true), fnLen = v.getUint32(12, true);
      const fn = fnLen > 0 && fnPtr + fnLen <= buf.byteLength ? dec.decode(new Uint8Array(buf, fnPtr, fnLen)) : `#${fnPtr}`;
      return `(Blood trap kind ${kind}, expr ${expr}, in ${fn})`;
    } catch { return ""; }
  }

  // What each route has shown, by the number artery_route gives it: how many JSPI runs it has
  // made without waiting on the Worker, or NEVER_SYNC once it has waited. A route that has run
  // SYNC_AFTER times without waiting runs without JSPI from then on (saves ~20 µs a request);
  // if it then does wait, the sync run stops at that call and the request runs again under JSPI.
  // Route 0 (no route: a 404 or 405) never waits.
  const seen = new Map();

  // Runs `request` on `it`. Answers the Response, or RETRY when a sync run needed JSPI after all
  // (`it` is dropped then: the run was cut short inside the module).
  async function serve(it, request, env, state, forceJspi) {
    const ex = it.inst.exports;
    const ctx = it.ctx;
    const method = request.method, url = request.url;
    const handle = nextHandle();
    // No headers cross here: the module asks for the ones it reads. The body does, when the
    // route reads it (artery_route says), or always without artery_route.
    let route = -1, body = true;
    let p = 0, size = 0, used = 0;
    if (it.route) {
      let info;
      try {
        [p, size, used] = writeRequest(ex, method, url, NO_HEADERS, EMPTY, handle);
        info = it.route(p, used) >>> 0;
      } catch (e) {
        console.error("artery: request trapped:", e?.message ?? e, trapMessage(it.inst));
        return new Response("Internal Server Error\n", { status: 500 });
      }
      route = info >>> 1;
      body = (info & 1) === 1;
      if (body) ex.blood_free(p, size);
    }
    if (body) {
      if (state.body === null) state.body = request.body === null ? EMPTY : new Uint8Array(await request.arrayBuffer());
      [p, size, used] = writeRequest(ex, method, url, NO_HEADERS, state.body, handle);
    }
    const runs = route > 0 ? seen.get(route) ?? 0 : 0;
    const sync = !forceJspi && route >= 0 && (route === 0 || runs >= SYNC_AFTER);
    ctx.env = env;
    ctx.bodies = null; // SPORTSLINE: fetched bodies are per request
    ctx.d1tx = null;
    ctx.exec = state.exec ?? null;
    ctx.out = null;
    ctx.pending = null;
    ctx.io = 0;
    ctx.sync = sync;
    ctx.req = request;
    ctx.reqId = handle;
    let ok = false;
    try {
      if (sync) it.sync(p, used);
      else await it.handle(p, used);
      ex.blood_free(p, size);
      ok = ctx.out !== null;
    } catch (e) {
      ctx.sync = false;
      ctx.env = null;
      ctx.req = null;
      ctx.reqId = 0;
      // Newer V8s refuse the call themselves (SuspendError) before the import runs.
      if (sync && (e === NEEDS_JSPI || (WebAssembly.SuspendError && e instanceof WebAssembly.SuspendError))) {
        seen.set(route, NEVER_SYNC);
        return RETRY;
      }
      console.error("artery: request trapped:", e?.message ?? e, trapMessage(it.inst));
    }
    ctx.sync = false;
    ctx.req = null;
    ctx.reqId = 0;
    if (ok && !sync && route > 0 && runs !== NEVER_SYNC) seen.set(route, ctx.io ? NEVER_SYNC : runs + 1);
    const out = ctx.out;
    ctx.env = null;
    ctx.out = null;
    if (ok && reuse && pool.length < POOL_MAX && ex.memory.buffer.byteLength <= MEMORY_MAX) pool.push(it);
    if (!ok) return new Response("Internal Server Error\n", { status: 500 });
    if (out.r2) return serveR2(request, out, env);
    if (out.ws) return connect(request, out, env, state.exec);
    const noBody = method === "HEAD" || out.status === 204 || out.status === 304;
    return new Response(noBody || out.body === null ? null : out.body, { status: out.status, headers: out.headers });
  }

  // A route answered artery.websocket(room): hand the upgrade request to that object, whose
  // class's fetch() accepts the socket.
  async function connect(request, out, env, exec) {
    let binding = "", name = "", id = "";
    for (const [k, v] of out.headers) {
      const n = k.toLowerCase();
      if (n === "x-artery-ws-binding") binding = v;
      else if (n === "x-artery-ws-name") name = decodeURIComponent(v);
      else if (n === "x-artery-ws-id") id = v;
    }
    // SPORTSLINE: the object answers a non-upgrade itself (LiveHub's own 426, as production's).
    const ns = namespace(env, exec?.exports, binding);
    if (!ns) {
      console.error(`artery: no Durable Object namespace bound as ${binding}`);
      return new Response("Internal Server Error\n", { status: 500 });
    }
    const stub = id ? ns.get(ns.idFromString(id)) : ns.get(ns.idFromName(name));
    const headers = new Headers(request.headers);
    headers.set("x-artery-name", encodeURIComponent(name));
    return stub.fetch(new Request(request.url, { method: request.method, headers }));
  }

  // SPORTSLINE, parity only: drive the objects' alarms tick by tick, as parity/api/job.ts and
  // `slserver job` do, and dump their storage. Answers only with SL_PARITY_ALARMS=manual.
  async function parity(request, env, exec) {
    const url = new URL(request.url);
    const ticks = (url.searchParams.get("ticks") ?? "").split(",").filter(Boolean).map(Number);
    const ns = (binding) => namespace(env, exec?.exports, binding);
    const stubOf = (binding, name) => ns(binding).get(ns(binding).idFromName(name));
    let out = "";
    try {
      if (url.pathname === "/__parity/scheduler") {
        const s = stubOf("SCHEDULER", "global");
        PARITY_OBJECTS.add("SCHEDULER\nglobal");
        for (const t of ticks) { PARITY_NOW = t; await s.__parityClearAlarm(); await s.__parityAlarm(); }
      } else if (url.pathname === "/__parity/viewer-sync") {
        const v = stubOf("VIEWER_SYNC", "v1");
        PARITY_OBJECTS.add("VIEWER_SYNC\nv1");
        PARITY_NOW = ticks[0];
        await v.start("v1").catch((e) => console.error(`[viewer-sync] start failed: ${e?.message ?? e}`));
        for (const t of ticks) { PARITY_NOW = t; await v.__parityClearAlarm(); await v.__parityAlarm(); }
      } else if (url.pathname === "/__parity/world-build") {
        // The schedule sync (Blood's route), then one poll per tracked Game, in tracking order.
        const r = await fetch(new Request(new URL("/__parity-blood/world-build", url), { method: "POST" }), env, exec);
        if (!r.ok) return new Response(`failed: world build ${r.status}\n`);
        for (const key of [...PARITY_OBJECTS]) {
          const [binding, name] = key.split("\n");
          if (binding !== "LIVE_GAME") continue;
          const g = stubOf(binding, name);
          await g.__parityClearAlarm(); await g.__parityAlarm();
        }
        return new Response("ok\n");
      } else if (url.pathname === "/__parity/world-alerts") {
        // Each Game with an alarm (tracked), in tracking order: its last 14 minutes forgotten,
        // then polled again.
        PARITY_NOW = ticks[0];
        for (const key of [...PARITY_OBJECTS]) {
          const [binding, name] = key.split("\n");
          if (binding !== "LIVE_GAME") continue;
          const g = stubOf(binding, name);
          if ((await g.__parityDump()).alarm === null) continue;
          await g.__parityForget(ticks[0]);
          await g.__parityClearAlarm(); await g.__parityAlarm();
        }
        PARITY_NOW = 0;
        return new Response("ok\n");
      } else if (url.pathname === "/__parity/load-actors") {
        // Every object's storage and alarm from a dump (`cls|name|key|json`, `cls|name|@alarm|at`,
        // the body), each value put as JSON.parse of its text: state another version wrote
        // (parity/worker/do-compat.sh). Alarms go where manual parity keeps them.
        const binding = Object.fromEntries(Object.entries(classes).map(([b, c]) => [c, b]));
        const by = new Map();
        for (const line of (await request.text()).split("\n")) {
          if (!line) continue;
          const [cls, name, key] = line.split("|", 3);
          const value = line.slice(cls.length + name.length + key.length + 3);
          const k = `${binding[cls]}\n${name}`;
          if (!by.has(k)) by.set(k, { kv: [], alarm: null });
          if (key === "@alarm") by.get(k).alarm = Number(value); else by.get(k).kv.push([key, value]);
        }
        for (const [k, d] of by) { const [b, n] = k.split("\n"); PARITY_OBJECTS.add(k); await stubOf(b, n).__parityLoad(d.kv, d.alarm); }
        return new Response(`loaded ${by.size}\n`);
      } else if (url.pathname === "/__parity/call") {
        // One of an object's production RPC methods, no arguments: ?binding=&name=&method= (its
        // answer as a JavaScript caller gets it, JSON).
        const v = await stubOf(url.searchParams.get("binding"), url.searchParams.get("name"))[url.searchParams.get("method")]();
        return new Response(JSON.stringify(v) + "\n");
      } else if (url.pathname === "/__parity/reset-rates") {
        // The oracle runs each /api/v1 request with a fresh ViewerSync (P-MCP-HARNESS): every
        // touched ViewerSync's rate windows cleared.
        for (const key of [...PARITY_OBJECTS]) { const [b, n] = key.split("\n"); if (b === "VIEWER_SYNC") await stubOf(b, n).__parityResetRates(); }
        return new Response("ok\n");
      } else if (url.pathname === "/__parity/stats") {
        // The instance pool: how many, each one's linear memory (H-POOL).
        return new Response(JSON.stringify({ pooled: pool.length, memory: pool.map((it) => it.inst.exports.memory.buffer.byteLength) }) + "\n");
      } else if (url.pathname === "/__parity/clock") {
        // The clock every request and object reads from now on (parity flows' advanceMs).
        PARITY_NOW = ticks[0] ?? 0;
        return new Response("ok\n");
      } else if (url.pathname === "/__parity/events") {
        // Each LiveHub publish, a JSON array a line (Hub.Record's form).
        return new Response(PARITY_PUBLISHES.map((e) => e + "\n").join(""));
      } else if (url.pathname === "/__parity/alarm") {
        // One object's alarm at a tick: ?binding=&name=&ticks=<t>
        const o = stubOf(url.searchParams.get("binding"), url.searchParams.get("name"));
        PARITY_NOW = ticks[0]; await o.__parityClearAlarm(); await o.__parityAlarm();
        return new Response("ok\n");
      } else if (url.pathname !== "/__parity/dump") return new Response("no such parity route\n", { status: 404 });
    } catch (e) {
      PARITY_NOW = 0;
      return new Response(`failed: ${e?.message ?? e}\n`);
    }
    PARITY_NOW = 0;
    // Every object touched: its storage then alarm, by class and name (actor_dump's order).
    const rows = [];
    for (const key of PARITY_OBJECTS) {
      const [binding, name] = key.split("\n");
      const d = await stubOf(binding, name).__parityDump();
      if (d.kv.length === 0 && d.alarm === null) continue;
      rows.push([classes[binding], name, d]);
    }
    // ?order=touched: in the order each object was first reached (a world's tracking order), not by name.
    if (url.searchParams.get("order") !== "touched") rows.sort((a, b) => { const x = `${a[0]}|${a[1]}`, y = `${b[0]}|${b[1]}`; return x < y ? -1 : x > y ? 1 : 0; });
    const lines = [];
    for (const [cls, name, d] of rows) {
      for (const [k, v] of d.kv) lines.push(`${cls}|${name}|${k}|${v}`);
      if (d.alarm !== null) lines.push(`${cls}|${name}|@alarm|${d.alarm}`);
    }
    out = lines.join("\n");
    return new Response(out + "\n");
  }

  async function fetch(request, env, exec) {
    if (env?.SL_PARITY_ALARMS === "manual" && new URL(request.url).pathname.startsWith("/__parity/")) return parity(request, env, exec);
    const state = { body: null, exec };
    const res = await serve(pool.pop() ?? instantiate(), request, env, state, false);
    return res === RETRY ? serve(pool.pop() ?? instantiate(), request, env, state, true) : res;
  }

  // A warm-up at load time, in the isolate's startup rather than in its first request: make the
  // first instance and send it a request for a path no app has. That does the lazy compilation
  // of the module's request path and the wrappers ahead of time (on workerd the first request
  // went from ~8 ms of CPU to ~2 ms, a JavaScript Worker's). Logs are muted; if anything throws
  // the instance is dropped.
  function warmUp(times) {
    if (!(times > 0)) return;
    const it = instantiate();
    const ex = it.inst.exports;
    it.ctx.warming = true;
    it.ctx.sync = true;
    it.ctx.req = { headers: new Headers(WARM_HEADERS) };
    try {
      for (let i = 0; i < times; i++) {
        it.ctx.reqId = nextHandle();
        const [p, size, used] = writeRequest(ex, "GET", "https://artery.invalid/.artery/warm-up", NO_HEADERS, EMPTY, it.ctx.reqId);
        if (it.route) it.route(p, used);
        it.sync(p, used);
        ex.blood_free(p, size);
        const out = it.ctx.out;
        it.ctx.out = null;
        it.ctx.pending = null;
        if (!out) return;
        new Response(out.body, { status: out.status, headers: out.headers });
      }
      it.ctx.warming = false;
      it.ctx.sync = false;
      it.ctx.req = null;
      it.ctx.reqId = 0;
      pool.push(it);
    } catch {}
  }
  // A call to a Durable Object, inside it: runs the module's artery_object on a pooled
  // instance, always under JSPI (its storage is synchronous, but alarms and calls out wait).
  // Answers [ok, JSON text or reason].
  async function object(state, env, binding, name, op, args) {
    const it = pool.pop() ?? instantiate();
    const ex = it.inst.exports;
    const ctx = it.ctx;
    if (!it.object) return [false, "this module has no Durable Object entry (artery_object)"];
    const id = state.id.toString();
    if (env?.SL_PARITY_ALARMS === "manual" && name) PARITY_OBJECTS.add(`${binding}\n${name}`);
    ctx.env = env;
    ctx.exec = null;
    ctx.object = { state, binding, name, id };
    ctx.d1tx = null;
    ctx.reply = null;
    ctx.pending = null;
    let ok = false, p = 0, size = 0;
    try {
      let used;
      [p, size, used] = writeStrings(ex, [binding, name, id, op, args]);
      await it.object(p, used);
      ex.blood_free(p, size);
      ok = ctx.reply !== null;
    } catch (e) {
      console.error(`artery: ${binding} ${op} trapped:`, e?.message ?? e, trapMessage(it.inst));
    }
    const reply = ctx.reply;
    ctx.env = null;
    ctx.object = null;
    ctx.reply = null;
    if (ok && reuse && pool.length < POOL_MAX && ex.memory.buffer.byteLength <= MEMORY_MAX) pool.push(it);
    return ok ? reply : [false, `${binding}.${op} trapped`];
  }

  // The class a Worker exports for a Durable Object: `class Room extends handle.objectClass(DurableObject, "ROOMS")`.
  // Its RPC method artery(op, args, name) runs the call; alarm() runs the `alarm` operation
  // (a failure throws, so Cloudflare retries it). The object's name, when it was made by
  // name, comes with each call; for alarms it is ctx.id.name where the runtime has it, else
  // what the first call said, kept in a table of its own (artery_meta), out of the way of the
  // object's key-value storage.
  function remembered(st) {
    try { return st.sql.exec("SELECT v FROM artery_meta WHERE k = 'name'").raw().next().value?.[0]; } catch { return undefined; }
  }
  function objectClass(Base, binding) {
    return class extends Base {
      async artery(op, args, name) {
        let known = this.ctx.id.name ?? this.arteryName;
        if (name && !known) {
          this.arteryName = known = name;
          try {
            const st = this.ctx.storage;
            st.sql.exec("CREATE TABLE IF NOT EXISTS artery_meta (k TEXT PRIMARY KEY, v TEXT)");
            st.sql.exec("INSERT OR IGNORE INTO artery_meta (k, v) VALUES ('name', ?)", name);
          } catch {}
        }
        return object(this.ctx, this.env, binding, name || known || "", op, args);
      }
      // SPORTSLINE, parity only: the manual alarm cleared (the runtime clears a firing one), and
      // this object's storage for the actors' dump (job.ts's `cls|name|key|json` form).
      async __parityResetRates() { for (const k of (await this.ctx.storage.list({ prefix: "sl:rate:" })).keys()) await this.ctx.storage.delete(k); }
      async __parityClearAlarm() { await this.ctx.storage.delete("__sl_alarm"); }
      async __parityLoad(kv, alarm) {
        for (const [k, v] of kv) await this.ctx.storage.put(k, JSON.parse(v));
        if (alarm !== null) await this.ctx.storage.put("__sl_alarm", alarm);
      }
      // `alarm` can't be called over RPC: this runs the object's own alarm() inside it.
      async __parityAlarm() { await this.alarm(); }
      async __parityDump() {
        const m = await this.ctx.storage.list();
        return { kv: [...m].filter(([k]) => k !== "__sl_alarm").map(([k, v]) => [k, JSON.stringify(v)]), alarm: m.get("__sl_alarm") ?? null };
      }
      async alarm() {
        const name = this.ctx.id.name ?? this.arteryName ?? remembered(this.ctx.storage) ?? "";
        const [ok, out] = await object(this.ctx, this.env, binding, name, "alarm", "");
        if (!ok) throw new Error(`${binding} alarm: ${out}`);
      }
      // WebSockets, with Cloudflare's hibernation API: the runtime holds the sockets, so the
      // object can be evicted between messages. Each is tagged with an id (its artery.Socket)
      // and carries the object's name in its attachment. The on_connect/on_message/on_close
      // operations run when the class declares them.
      async fetch(request) {
        if ((request.headers.get("upgrade") ?? "").toLowerCase() !== "websocket") {
          return new Response("Upgrade Required\n", { status: 426 });
        }
        const name = decodeURIComponent(request.headers.get("x-artery-name") ?? "") || (this.ctx.id.name ?? "");
        const [client, server] = Object.values(new WebSocketPair());
        const sid = crypto.randomUUID();
        this.ctx.acceptWebSocket(server, [sid]);
        server.serializeAttachment({ sid, name });
        await this.socketEvent(name, "on_connect", [{ id: sid }]);
        return new Response(null, { status: 101, webSocket: client });
      }
      async webSocketMessage(ws, message) {
        const a = ws.deserializeAttachment() ?? {};
        const text = typeof message === "string" ? message : dec.decode(message);
        await this.socketEvent(a.name ?? "", "on_message", [{ id: a.sid }, text]);
      }
      async webSocketClose(ws, code, reason) {
        const a = ws.deserializeAttachment() ?? {};
        await this.socketEvent(a.name ?? "", "on_close", [{ id: a.sid }, code ?? 1005, reason ?? ""]);
        try { ws.close(code, reason); } catch {}
      }
      async webSocketError(ws) {
        const a = ws.deserializeAttachment() ?? {};
        await this.socketEvent(a.name ?? "", "on_close", [{ id: a.sid }, 1006, "error"]);
      }
      async socketEvent(name, op, args) {
        const [ok, out] = await object(this.ctx, this.env, binding, name, op, args.map((x) => JSON.stringify(x)).join("\n"));
        if (!ok && out !== `no operation \`${op}\``) console.error(`artery: ${binding} ${op}: ${out}`);
      }
    };
  }

  warmUp(options.warm ?? WARM_TIMES);
  // SPORTSLINE (H-CRON): the Worker's scheduled handler runs the module's `sl_scheduled`.
  fetch.scheduled = async (controller, env, exec) => {
    const it = pool.pop() ?? instantiate();
    const ex = it.inst.exports;
    if (!ex.sl_scheduled) throw new Error("this module has no scheduled entry (sl_scheduled)");
    it.ctx.env = env;
    it.ctx.exec = exec ?? null;
    it.ctx.bodies = null;
    try { await WebAssembly.promising(ex.sl_scheduled)(); }
    catch (e) { console.error("scheduled trapped:", e?.message ?? e, trapMessage(it.inst)); return; }
    finally { it.ctx.env = null; }
    if (reuse && pool.length < POOL_MAX && ex.memory.buffer.byteLength <= MEMORY_MAX) pool.push(it);
  };
  // SPORTSLINE: a production-named method on a class in worker.js runs the Blood op `op`.
  fetch.call = async (self, op, args) => {
    const [ok, out] = await self.artery(op, args.map((a) => JSON.stringify(a === undefined ? null : a)).join("\n"));
    if (!ok) throw new Error(out);
    return out === "" ? undefined : JSON.parse(out);
  };
  // SPORTSLINE, parity only: what the LiveHub published (worker.js calls this when parity is on).
  fetch.parityRecord = (events) => { PARITY_PUBLISHES.push(`[${events.map((e) => JSON.stringify(e)).join(",")}]`); };
  fetch.object = object;
  fetch.objectClass = objectClass;
  fetch.stats = () => ({ pooled: pool.length, memory: pool.map((it) => it.inst.exports.memory.buffer.byteLength) });
  return fetch;
}
