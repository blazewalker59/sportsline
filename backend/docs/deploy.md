# Deploying: two Workers, one domain

```
browser / Mac app ──▶ sportsline (Blood, the front door: custom domains, D1, Durable Objects, cron, secrets)
                        ├─ its paths: /api/* (incl. /api/auth/*), /mcp, /live, /logo, /health, /csp-report, /native/connect*
                        └─ everything else ──WEB service binding──▶ sportsline-web (the TS app: pages, assets, server functions)
                                                                        └─ BLOOD binding (entrypoint Backend) ──▶ sportsline
```

- **`sportsline` = Blood** (`backend/worker/wrangler.prod.jsonc`). It keeps production's Worker
  name, custom domains (sportsline.dev, www), D1, the Durable Object namespaces and their
  migration list (v1–v5), the `*/5` cron and every secret.
- **`sportsline-web` = the TS web app** (the repo root's `wrangler.jsonc`). No routes, no D1, no
  Durable Objects, no cron. Its only secret is `SL_WEB_GATE`.
- **Routing** is Blood's `isBloodPath` (`backend/worker/worker.js`). It must equal the web app's
  (`src/lib/blood/client.ts`); keep the two lists in step.
- **The gate:** the web Worker sends `x-sportsline-web: <SL_WEB_GATE>` on every call to Blood.
  `/api/v1/fn/*` answers only with it (404 otherwise). In production (`SL_LIVE_WRITES=1`) Blood
  refuses every server function while `SL_WEB_GATE` is unset.
- **Rollback stays instant.** The domains never move, so rolling `sportsline` back to a JS version
  serves the whole JS app again, pages included; `sportsline-web` just goes idle.

## Secrets (names only; never print values)

| Worker | Secrets |
|---|---|
| `sportsline` | `BETTER_AUTH_SECRET`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `KALSHI_ENCRYPTION_KEY`, `ESPN_ENCRYPTION_KEY`, `VAPID_PRIVATE_JWK`, `SL_WEB_GATE`, and `ODDS_API_KEY` (optional; production runs without it) |
| `sportsline-web` | `SL_WEB_GATE` (the same value) |

## The cutover (from the JS Worker; run only with the owner's go)

```sh
# 0. Pre-flight (read-only). Note the serving JS version ($JS) and a D1 restore point ($BOOKMARK).
wrangler deployments list --name sportsline
wrangler d1 time-travel info sportsline-db
wrangler secret list --name sportsline                      # names above, minus SL_WEB_GATE
gh workflow disable CI -R blazewalker59/sportsline          # the JS deploy must not race the cutover

# 1. Build and check (CI does this on every PR).
cd backend && blood check && blood test sl slnet slserver && ./test/golden/run.sh && ./worker/build.sh

# 2. The web Worker first (Blood's WEB binding needs it to exist). Not routed: nothing reaches it yet.
#    From the repo root, with the client build (routes removed, BLOOD → sportsline entrypoint Backend):
npx wrangler deploy dist/server/index.js --config wrangler.jsonc --env production   # → sportsline-web

# 3. The gate on both Workers: one fresh value, never printed. On `sportsline`, `versions secret put`
#    adds it to a new, undeployed version, so $JS keeps serving and stays the rollback target.
G=$(openssl rand -hex 32)
printf %s "$G" | npx wrangler secret put SL_WEB_GATE --name sportsline-web
printf %s "$G" | npx wrangler versions secret put SL_WEB_GATE --name sportsline
unset G

# 4. Schema: apply any new migration (repo-root drizzle/) before the code that needs it.
npx wrangler d1 migrations apply sportsline-db --remote -c backend/worker/wrangler.prod.jsonc

# 5. Blood: upload (it inherits the secrets, SL_WEB_GATE included), then serve it at 100%.
cd backend && npx --prefix .. wrangler versions upload -c worker/wrangler.prod.jsonc \
  --var SPORTSLINE_VERSION:$(git rev-parse HEAD) --message "Blood $(git rev-parse --short HEAD)"   # → $BLOOD
npx --prefix .. wrangler versions deploy $BLOOD@100% --name sportsline -y
curl -fsS https://sportsline.dev/health                    # {"ok":true,"version":"<sha>"}
```

**Why straight to 100%:** during a percentage split of `sportsline`, the web Worker's calls to
Blood are versioned like any request, so some would reach the JS version. That version has
neither the `Backend` entrypoint nor `/api/v1/fn`. Use a gradual split only after
version-pinned binding calls are proven on a shadow pair (`sportsline-shadow` +
`sportsline-web-shadow`). Without the split topology, the same upload can roll out gradually.

## Verify (read-only)

`/health`; the landing page signed out; sign in; the Timeline, a Game, Follows, Predictions,
Fantasy and Alerts; `/api/v1/me` with a Mac app token; a `/live` socket. Watch Workers Logs for
both Workers and `error_events` (`/admin`).

## Rollback

```sh
npx wrangler rollback $JS --name sportsline --message "rollback to JS"   # instant: the JS app serves everything again
gh workflow enable CI -R blazewalker59/sportsline                        # only if the JS deploy is wanted again
```

- Rows and Durable Object state that Blood wrote stay readable by the JS Worker: same schema, the
  same storage format both ways.
- Blood leaves three things the JS Worker never reads: LiveGame `_knownPlayers`, ViewerSync
  `sl:rate:*`, and an `artery_meta` table.
- `sportsline-web` and `SL_WEB_GATE` can stay; neither does anything once the JS Worker serves.
- D1 Time Travel to `$BOOKMARK` is the last resort, only if data was corrupted: it rewinds
  everything after the bookmark.

## CI

- `.github/workflows/backend.yml` checks, tests, builds the Worker and runs the golden suite on
  every change under `backend/`.
- Deploy jobs come with the CI change for the split (owned separately). The web job deploys
  `sportsline-web` and stops applying migrations. A backend job applies migrations, then runs
  `versions upload` + `versions deploy` for `sportsline` behind an environment approval.
