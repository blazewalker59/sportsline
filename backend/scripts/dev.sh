#!/bin/sh
# The Blood Worker locally (wrangler dev on 127.0.0.1:8787): build, a local D1 with the repo's
# migrations (../drizzle), then serve. It reads the public Sources for real; with no secrets set it
# can't unseal accounts, and Kalshi/ESPN writes are refused (SL_LIVE_WRITES unset). Put local vars
# in worker/.dev.vars (e.g. BETTER_AUTH_SECRET=<anything>, BETTER_AUTH_URL=http://localhost:8787).
# The web app runs separately (repo root); see docs/deploy.md for the split.
set -e
cd "$(dirname "$0")/.."
./worker/build.sh
WR="npx --prefix .. wrangler"
(cd worker && $WR d1 migrations apply DB --local)
(cd worker && exec $WR dev --port "${PORT:-8787}" --ip 127.0.0.1)
