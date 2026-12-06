# Sportsline API v1

The public JSON API, for the native client and anything else outside the web app (docs/adr/0013). Experimental: read-only, and only the slice needed to show the live Timeline and a Game. The web app runs the same handlers through its server functions.

Base URL: `https://sportsline.dev` (locally `http://localhost:3000`). Domain words (Scope, Follow, Sports Day, Game Milestone…) are as CONTEXT.md defines them.

## Auth

Every endpoint needs a signed-in Viewer, one of:

- **API token** (native clients): `Authorization: Bearer sl_…`. Make one on the Agents page; it's shown once. The same tokens Agents use for `/mcp` (docs/adr/0007).
- **Session cookie** (the web app): Better Auth's cookie, as the browser already sends it.

If an `Authorization` header is sent, it alone decides: a bad or revoked token is a 401 even with a valid cookie. Each token may make 60 requests a minute across `/api/v1` and `/mcp`; past that, a 429 with `Retry-After` (seconds).

## Responses

JSON, `cache-control: no-store`. Answers may gain fields within v1: ignore fields you don't know. Times are ISO 8601 UTC strings; Sports Days are `YYYY-MM-DD` (the day rolls over at 6am Eastern).

Errors are always:

```json
{ "error": { "code": "bad_request", "message": "follows: Invalid input: expected string, received undefined" } }
```

| Status | `code` |
| --- | --- |
| 400 | `bad_request`: a parameter failed validation (the message names it) |
| 401 | `unauthorized`: no or bad credentials; `WWW-Authenticate: Bearer realm="sportsline"` |
| 404 | `not_found`: no such endpoint, or no such Game |
| 405 | `method_not_allowed`: everything is `GET` |
| 429 | `rate_limited`: see `Retry-After` |
| 500 | `internal`: reported on our side; try again |

JSON Schemas for every answer, the `/live` frame, the error and each endpoint's input are in [`api/schema/`](../api/schema) (draft 2020-12, named types under `$defs`). Regenerate with `bun scripts/export-api-schema.ts`.

## Endpoints

### `GET /api/v1/me`

Who the Viewer is, their Follows, Read Marker and League order. Schema: `me.response.json`.

`leagues.order` is the League row's order and `leagues.hidden` the Leagues left out of All. `follows[].follow` is a `ViewerFollow`: `{kind:"league",league}`, `{kind:"team",teamId}` or `{kind:"player",playerId}`. Also carries web preferences (`priceDisplay`, `firstRunDone`, `isAdmin`) a native client can ignore.

### `GET /api/v1/timeline`

One page (up to 100 items, newest first) of a Sports Day's Timeline. Schema: `timeline.response.json`.

| Query | |
| --- | --- |
| `follows` | **Required** (may be empty, which returns nothing). Comma-separated Follows: `league:nfl`, `team:tm_…`, `player:pl_…`, `game:gm_…`. |
| `includeRoutine` | `true`/`1` to include Routine Plays for League and Game Follows (the web app always does; Highlights is a client filter). Team and Player Follows always include them. |
| `sportsDay` | `YYYY-MM-DD`; default today's. |
| `before` | Cursor: the previous page's `nextBefore`. |

Build `follows` from `/me` the way the web app builds a Scope: Following is the Viewer's Follows; All is `league:<l>` for each League in `leagues.order` that isn't hidden and isn't college (`cfb`, `cbb`; college Games come in only as `game:` Follows); a single League is `league:<l>`. `nextBefore` is null on the last page.

### `GET /api/v1/games`

Every Game on a Sports Day (`?sportsDay=`, default today's), by start time, with score and Situation. Schema: `games.response.json`.

### `GET /api/v1/games/{gameId}`

Game Detail: the scoreboard, the box score (or null) and every Play and Game Milestone in Game order. 404 if there's no such Game. Schema: `game-detail.response.json`.

## Live: `/live`

A WebSocket to the Live Hub (docs/adr/0001, "Fan-out"), carrying what happens after you connect. Send the same `Authorization: Bearer sl_…` header on the upgrade request (a missing or bad one gets a plain 401 before the upgrade).

```
wss://sportsline.dev/live?follows=league:nfl,team:tm_x&routine=1
wss://sportsline.dev/live?game=gm_x
```

- **Query**: `follows` as on `/timeline`; `routine=1` to get Routine Plays for League and Game Follows; or `game=<gameId>` for one Game.
- **Frames** (server → client): each text frame is a JSON array of events (schema: `live.frame.json`):
  - `{"type":"upsert","item":TimelineItem}`: a new Play or Milestone, or a Revision of one (same `id`; replace it in place). An Overturn arrives as a new `kind:"overturn"` item plus an upsert of the original with `status:"overturned"`.
  - `{"type":"remove","id":…,"gameId":…}`: a Removal; drop it.
  - `{"type":"game","game":GameSummary}`: a Game's new score, status or Situation.
- **Keepalive**: send the text `ping` every ~25s; the Hub answers `pong` (without waking up). Ignore `pong` when parsing.
- **Reconnect**: the Hub keeps no history and never replays. On any close, reconnect with jittered exponential backoff (the web app waits between half and all of `min(30s, 1s·2^attempt)`), reconnect at once when the network or app comes back, and **after every reconnect refetch** `/timeline` (first page) and `/games` to fill the gap. Merge by item `id`.

## Try it locally

```sh
bun install && bun run db:migrate:local && bun run dev
```

Sign in at http://localhost:3000 and make a token on the Agents page (needs Google credentials in `.dev.vars`), or insert a test Viewer and token straight into the local D1:

```sh
TOKEN=sl_localNativeTestToken0123456789abcdefghijk
HASH=$(printf %s "$TOKEN" | shasum -a 256 | cut -d' ' -f1)
bunx wrangler d1 execute sportsline-db --local --command "
  INSERT INTO user (id,name,email,email_verified,created_at,updated_at)
    VALUES ('u_local','Local Viewer','local@example.com',1,0,0);
  INSERT INTO api_tokens (id,viewer_id,name,token_hash,prefix,scopes,created_at)
    VALUES ('tok_local','u_local','Mac app','$HASH','sl_localNa','[\"read\"]','2026-12-05T00:00:00Z');"
```

Then:

```sh
AUTH="Authorization: Bearer $TOKEN"
curl -H "$AUTH" localhost:3000/api/v1/me
curl -H "$AUTH" "localhost:3000/api/v1/timeline?follows=league:nfl,league:nba,league:nhl,league:mlb&includeRoutine=true"
curl -H "$AUTH" "localhost:3000/api/v1/timeline?follows=league:nfl&includeRoutine=true&before=2026-12-05T22:34:32.900Z"
curl -H "$AUTH" localhost:3000/api/v1/games
curl -H "$AUTH" localhost:3000/api/v1/games/gm_…
websocat -H "$AUTH" "ws://localhost:3000/live?follows=league:nhl&routine=1"   # type: ping
```

The Scheduler starts on the first request and syncs today's schedules within a minute or so; until then `/games` may be empty.
