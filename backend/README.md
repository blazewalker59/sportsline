# Sportsline backend (Blood)

The whole Sportsline backend, written in [Blood](https://github.com/anomalyco/blood) 0.0.19 and run
on Cloudflare Workers through [Artery](https://github.com/matthewp/artery)'s host layer. That
covers auth and sessions, D1, the Durable Objects, cron, ingest of every Source, push, Kalshi and
Fantasy, `/api/v1`, `/mcp` and `/live`. The TypeScript web app at the repo root is a client of
it, and so is the Mac app (`native/`).

| Directory | What |
|---|---|
| `sl/` | The pure core: model, every League parser, timeline, live diff, Stakes, Kalshi pricing, Sharp, Fantasy, time zones |
| `slnet/` | A TLS 1.2 client (native only: Workers use workerd's TLS) |
| `slsources/` | The Sources (six Leagues), Kalshi, Sleeper and ESPN Fantasy clients |
| `slserver/` | The backend: routes, auth, storage, actors, jobs, push. Also a native CLI (`serve`, `migrate`, `api`) |
| `slworker/` | The Worker: D1, Durable Object storage, fetch, clock, cron, the classes' Blood side |
| `worker/` | `worker.js` (the five classes' glue), `build.sh`, `wrangler.jsonc` (local), `wrangler.prod.jsonc` |
| `vendor/` | Artery (MIT, with our marked shim fork) and patched Blood packages (`http`, `sql`; MIT): see each `VENDORED.md` |
| `test/golden/` | `/api/v1` regression against production's recorded answers |
| `docs/` | `api.md` (the API contract), `deploy.md` (two Workers, secrets, cutover, rollback) |

## Build, check, test

Needs Blood 0.0.19 (official release, macOS arm64 or Linux) on `PATH`, LLVM's `wasm-ld`
(`brew install lld`, or set `BLOOD_WASM_LD`), and `sqlite3` and `python3` for the golden suite.

```sh
cd backend
blood check                    # every package
blood test sl slnet slserver   # unit and property tests (215)
./worker/build.sh              # worker/build/app.wasm (~11.5 MB, ~3.8 MB gzip) + shim
./test/golden/run.sh           # 154 /api/v1 answers and the DB after the writes, identical to production's
./scripts/dev.sh               # the Worker locally on wrangler dev (127.0.0.1:8787)
```

CI (`.github/workflows/backend.yml`) runs the check, the tests, the Worker build and the golden suite.

## How it was verified

The port was built against production's TypeScript backend as its oracle: every Source parser,
every pure function over generated corpora, every `/api/v1` and `/mcp` request file, the browser
flows, the Scheduler and ViewerSync loops, LiveGame ingest, push (decrypted and verified), and
Durable Object state in both directions (JS → Blood and Blood → JS). All of it is byte-identical,
natively and through the Worker on workerd. That harness depends on recordings and on the old
backend's code, so it isn't part of this repo. `test/golden/` keeps a compact slice of it that
stays meaningful on its own.

Known gaps and workarounds live in comments next to the code (`C-…`/`H-…` ids). The shim's
changes are listed in `vendor/artery/VENDORED.md`.
