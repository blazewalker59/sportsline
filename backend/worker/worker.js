// The Worker: Artery's shim (our fork) running slworker's wasm, and production's five Durable
// Object classes under their own names. Each class answers production's RPC methods
// (H-DO-RPC-COMPAT) by running the Blood op behind it; the logic is Blood's (slworker/objects.blood).
// What stays here is the platform glue a class needs: LiveHub's WebSockets and LiveGame's
// one-poll-at-a-time chain, as production's classes do them.
import { DurableObject, WorkerEntrypoint } from "cloudflare:workers";
import { blood } from "./build/shim.mjs";
import app from "./build/app.wasm";

const handle = blood(app, {
	objects: { SCHEDULER: "Scheduler", VIEWER_SYNC: "ViewerSync", LIVE_GAME: "LiveGame", LIVE_HUB: "LiveHub" },
	// Blood op → production's method (a Blood caller reaches either version of an object).
	methods: {
		SCHEDULER: { ensure_running: "ensureRunning" },
		VIEWER_SYNC: { start: "start", sync_now: "syncNow", hit_rate: "hitRate" },
		LIVE_GAME: { track: "track", refresh: "refresh" },
		LIVE_HUB: { publish: "publish" },
	},
});
const call = handle.call;

// The split (two Workers, one domain): with a `WEB` service binding (the TS web app,
// `sportsline-web`), this Worker is the front door. Its own paths (the API, auth, MCP, the live
// socket and the edge's own) it answers; everything else (pages, their assets, the web app's
// server functions) goes to the web Worker whole. Without `WEB` it answers everything, as before.
// The list is the web app's `isBloodPath` (src/lib/blood/client.ts), kept equal by
// parity/worker/split-paths.py.
export function isBloodPath(pathname) {
	return pathname === "/api" || pathname.startsWith("/api/") || pathname === "/mcp" || pathname === "/live" ||
		pathname === "/health" || pathname === "/logo" || pathname === "/csp-report" ||
		pathname === "/native/connect" || pathname === "/native/connect/complete";
}

export default {
	fetch(request, env, ctx) {
		if (env.WEB && !isBloodPath(new URL(request.url).pathname)) return env.WEB.fetch(request);
		return handle(request, env, ctx);
	},
	// Production's cron (`*/5`): keep the Scheduler's loop running.
	scheduled: (controller, env, ctx) => handle.scheduled(controller, env, ctx),
};

// What the web Worker's `BLOOD` binding reaches (`"entrypoint": "Backend"`): Blood itself, every
// path (its `/_blood/fn` server-function answers included), never routed back to the web Worker.
export class Backend extends WorkerEntrypoint {
	fetch(request) { return handle(request, this.env, this.ctx); }
}

export class Scheduler extends handle.objectClass(DurableObject, "SCHEDULER") {
	ensureRunning() { return call(this, "ensure_running", []); }
}

export class ViewerSync extends handle.objectClass(DurableObject, "VIEWER_SYNC") {
	start(viewerId) { return call(this, "start", [viewerId]); }
	syncNow(viewerId) { return call(this, "sync_now", [viewerId]); }
	hitRate(tokenId) { return call(this, "hit_rate", [tokenId]); }
}

export class LiveGame extends handle.objectClass(DurableObject, "LIVE_GAME") {
	polling = Promise.resolve();
	// Polls one at a time (production's `exclusive`): a refresh() and the alarm could otherwise
	// both diff against the same stored items across a Source fetch.
	exclusive(run) { const next = this.polling.then(run); this.polling = next.catch(() => undefined); return next; }
	track(game, delayMs = 0) { return call(this, "track", [game, delayMs]); }
	refresh() { return this.exclusive(() => call(this, "refresh", [])); }
	// Parity only (parity/worker/world.sh's alerts run).
	__parityForget(now) { return call(this, "forget_recent", [now]); }
	alarm() { return this.exclusive(() => super.alarm()); }
}

export class LiveHub extends handle.objectClass(DurableObject, "LIVE_HUB") {
	constructor(ctx, env) {
		super(ctx, env);
		ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
	}
	async fetch(request) {
		if (request.headers.get("Upgrade") !== "websocket") return new Response("Expected WebSocket", { status: 426 });
		const filter = await call(this, "filter", [request.url]);
		const { 0: client, 1: server } = new WebSocketPair();
		this.ctx.acceptWebSocket(server);
		server.serializeAttachment(filter);
		return new Response(null, { status: 101, webSocket: client });
	}
	async publish(events) {
		if (this.env.SL_PARITY_ALARMS === "manual") handle.parityRecord(events);
		const live = [], filters = [];
		for (const ws of this.ctx.getWebSockets()) {
			const filter = ws.deserializeAttachment();
			if (!filter) continue;
			live.push(ws);
			filters.push(filter);
		}
		if (live.length === 0) return;
		const payloads = await call(this, "payloads", [events, filters]);
		live.forEach((ws, i) => {
			if (payloads[i] == null) return;
			try { ws.send(payloads[i]); } catch {}
		});
	}
	webSocketMessage() {}
	webSocketClose(ws, code) { ws.close([1005, 1006, 1015].includes(code) ? 1000 : code, "closing"); }
	webSocketError() {}
}

