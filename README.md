# Sportsline

A live, livestream-style Timeline of play-by-play across MLB, NBA, NFL, NHL,
and college football, filtered to the Teams, Players and Leagues you follow.
Predictions, Fantasy, and Agents sit on the same account. Domain language lives
in [CONTEXT.md](./CONTEXT.md); decisions in [docs/adr](./docs/adr); the design
language, Signal, in [docs/design/signal.md](./docs/design/signal.md). The
experimental JSON API for native clients is in [docs/api-v1.md](./docs/api-v1.md).

Deployed as a single Cloudflare Worker (TanStack Start + D1 + Durable Objects),
the same setup as dreamteam.

## Develop

```sh
bun install
bun run db:migrate:local
bun run dev                     # http://localhost:3000
```

Copy [.env.example](./.env.example) to `.dev.vars` for local secrets. Wrangler
reads `.dev.vars` (not `.env`) when you run `bun run dev`.

Any request starts the Scheduler, which syncs schedules every minute and
wakes a LiveGame per live Game.

`bun run ci` is the one quality gate: format, lint (`--max-warnings 0`),
typecheck, `db:check`, tests (vitest, with tear properties), the tear model
tests (`bun run test:model`), and the build. Tests run under `bun --bun` so
the SQLite-backed trading and agent suites are not skipped. GitHub Actions
runs that same script. `bun run fixtures:mlb <gamePk>` records a real StatsAPI
feed as a test fixture.

## Other people's data

Real people use this. Nobody working on it, a person or an agent, reads
anybody's rows but their own: not in D1, a backup, a log or a screenshot.

- Ask the production database for **counts only** (`count(*)`, `sum(...)` of a
  yes-or-no). Never select a name, an email, a title, a ticker, an amount, or
  an id that isn't yours.
- To see real rows, use your own account's, in a local or throwaway database,
  and delete it afterwards. Otherwise make people up
  (`src/__tests__/helpers/madeUpPeople.ts`).
- Don't write something that opens sealed rows outside the app: no script, no
  route, no admin screen ([ADR 0028](./docs/adr/0028-peoples-rows-are-sealed.md)).

`bun run test:sealed` runs every test again with each person's rows sealed.

## Deploy

Production is **https://sportsline.dev** (a Cloudflare Custom Domain declared in
`wrangler.jsonc`; `sportsline.blazewalker59.workers.dev` also serves it). Merges
to `main` deploy to production via GitHub Actions (no staging). The workflow
calls the shared reusable workflow (`blazewalker59/ci`, pinned by commit):
`bun run ci`, then `bun run migrate:remote`, `bun run deploy:dist` (the tested
`dist/`, never rebuilt) and a `/health` smoke check. A nightly run explores
fresh tear seeds. Deploy secrets live in the `production` environment.

**Before reverting or rolling back past
[ADR 0028](./docs/adr/0028-peoples-rows-are-sealed.md):** older code can't read
sealed rows. Set `SEAL_ROWS` to `undo` and wait until
`select count(*) from data_keys where state <> 'plain'` is 0 in production.
Nothing stops you otherwise: the older code doesn't know to check.

By hand: `bun run ship`. That is `bun run ci`, then `bun run migrate:remote`
(`wrangler d1 migrations apply sportsline-db --remote --env production`),
`bun run deploy:dist` and `bun run smoke`. Migrations are not a separate
manual step.

Worker secrets (`wrangler secret put <NAME> --env production`). Every name
`CloudflareEnv` treats as a secret is listed in
[.env.example](./.env.example):

- `BETTER_AUTH_SECRET`
- `BETTER_AUTH_URL`
- `GOOGLE_CLIENT_ID`
- `GOOGLE_CLIENT_SECRET`
- `KALSHI_ENCRYPTION_KEY` (32 bytes, base64; seals Kalshi keys)
- `ESPN_ENCRYPTION_KEY` (32 bytes, base64; seals ESPN session cookies)
- `ROW_ENCRYPTION_KEY` (32 bytes, base64; wraps the keys people's rows are
  sealed with; keep a copy, as losing it loses them), `SEAL_ROWS` and
  `CLEAR_PLAIN_ROWS` ([ADR 0028](./docs/adr/0028-peoples-rows-are-sealed.md))
- `ODDS_API_KEY` (sharp-book prices)
- `VAPID_PRIVATE_JWK` (Web Push private key)
- `OWNER_EMAILS` (who has the admin screen, comma-separated). Locked out?
  `bunx wrangler secret put OWNER_EMAILS --env production` puts it right at
  once, with no deploy; `/health` says `"owner": true` when there is one.

Public vars live in `wrangler.jsonc` under `env.production.vars`, not as
secrets: `CANONICAL_HOST`, `VAPID_PUBLIC_KEY`, `VAPID_SUBJECT`.
