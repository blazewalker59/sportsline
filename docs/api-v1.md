# Sportsline API v1

The public JSON API, for the native client and anything else outside the web app (docs/adr/0013). Experimental and read-only: the slice needed to show the live Timeline, a Game, the Viewer's Predictions and their Fantasy leagues. The web app runs the same handlers through its server functions.

Base URL: `https://sportsline.dev` (locally `http://localhost:3000`). Domain words (Scope, Follow, Sports Day, Game Milestone…) are as CONTEXT.md defines them.

## Auth

Every endpoint needs a signed-in Viewer, one of:

- **API token** (native clients): `Authorization: Bearer sl_…`. A native app gets a **device token** from [Sign in with browser](#sign-in-with-browser-nativeconnect); an Agent's token from the Agents page (docs/adr/0007) works too. Device tokens work on `/api/v1` and `/live` only (`/mcp` refuses them), are always read-only, and are listed under "Mac apps" on the Agents page, where the Viewer can revoke them.
- **Session cookie** (the web app): Better Auth's cookie, as the browser already sends it.

If an `Authorization` header is sent, it alone decides: a bad or revoked token is a 401 even with a valid cookie. Each token may make 60 requests a minute across `/api/v1` and `/mcp`; past that, a 429 with `Retry-After` (seconds).

## Sign in with browser: `/native/connect`

A loopback flow in the shape of RFC 8252. It looks like the web app's own Google sign-in: there's no Sportsline consent page.

1. The app listens on `127.0.0.1` (or `localhost`) on a port of its choosing, makes a random `state`, and opens the system browser at

   ```
   GET /native/connect?redirect=http://127.0.0.1:<port>/callback&state=<state>[&name=<device name>]
   ```

   - `redirect` must be exactly `http://127.0.0.1:<port>/callback` or `http://localhost:<port>/callback`: `http`, port 1–65535, path `/callback`, no user info, query or fragment. Anything else is a 400 page and no redirect at all.
   - `state`: 8–256 of `A–Z a–z 0–9 _ . ~ -`. Echoed back unchanged; the app must check it.
   - `name` (optional): what the Agents page calls the token, up to 60 chars (default `Mac`).
2. The browser goes straight to Google's account chooser (`prompt=select_account`), through Better Auth as on the web, so the token is for the same Viewer the web app has for that Google account (with their Kalshi and Fantasy links).
3. Back from Google, `/native/connect/complete` redirects (302) to the app:

   ```
   http://127.0.0.1:<port>/callback?token=sl_…&state=<state>        signed in
   http://127.0.0.1:<port>/callback?error=access_denied&state=<state>   cancelled or failed
   ```

   Keep the token in the Keychain and send it as `Authorization: Bearer`. The app's listener should answer the browser with a small "You're signed in, return to the app" page.

The request is kept in a signed, HttpOnly cookie for **5 minutes**, completes **once**, and only with a session made after it started; past those, the browser shows a short "start again from the app" page (no redirect). A Viewer has at most 10 Mac apps signed in: an eleventh signs out the least recently used. Signing out is revoking the token on the Agents page; a revoked token is a 401 at once.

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
| 404 | `not_found`: no such endpoint, Game or Fantasy league |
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

### `GET /api/v1/predictions`

The Predictions screen's main view: the Viewer's Kalshi link and their Predictions (every open one, then the last 100 settled), each with its chance, value, last day's odds and Legs (with each Leg's Game and Progress). Schema: `predictions.response.json`.

`linked` is false (and `connection` null, `predictions` empty) until the Viewer links a read-only Kalshi key in the web app: say so and point them there. `connection.status` is `error` (with `lastError`) when the key stopped working.

### `GET /api/v1/predictions/record`

Every Prediction the Viewer has made, compactly, for their Record (the web app builds the Record's ranges and calibration on the device from this, src/lib/kalshi/record.ts). `{ linked, record }`. Schema: `prediction-record.response.json`.

### `GET /api/v1/fantasy`

The Viewer's ESPN and Sleeper links and their Fantasy leagues in their order, each with its stored Matchup (both Lineups, scores, projections; category leagues' categories). Schema: `fantasy.response.json`.

`linked` is false (`espn` and `sleeper` null) until the Viewer links ESPN or Sleeper in the web app. A league with `enabled: false` is one they've turned off; `matchup.asOf` says how old its scores are.

### `GET /api/v1/fantasy/{leagueId}`

One league's page: the league with its Matchup, its Standings and its Scoring leaders. 404 if it isn't one of the Viewer's leagues. Schema: `fantasy-league.response.json`.

Read-only, by design: there's no cash-out, trading, roster move or linking over `/api/v1`. Those stay in the web app.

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

Sign in at http://localhost:3000 and make a token on the Agents page, or try `/native/connect` (both need Google credentials in `.dev.vars`), or insert a test Viewer and token straight into the local D1:

```sh
TOKEN=sl_localNativeTestToken0123456789abcdefghijk
HASH=$(printf %s "$TOKEN" | shasum -a 256 | cut -d' ' -f1)
bunx wrangler d1 execute sportsline-db --local --command "
  INSERT INTO user (id,name,email,email_verified,created_at,updated_at)
    VALUES ('u_local','Local Viewer','local@example.com',1,0,0);
  INSERT INTO api_tokens (id,viewer_id,name,token_hash,prefix,scopes,kind,created_at)
    VALUES ('tok_local','u_local','Mac app','$HASH','sl_localNa','[\"read\"]','device','2026-12-05T00:00:00Z');"
```

Then:

```sh
AUTH="Authorization: Bearer $TOKEN"
curl -H "$AUTH" localhost:3000/api/v1/me
curl -H "$AUTH" "localhost:3000/api/v1/timeline?follows=league:nfl,league:nba,league:nhl,league:mlb&includeRoutine=true"
curl -H "$AUTH" "localhost:3000/api/v1/timeline?follows=league:nfl&includeRoutine=true&before=2026-12-05T22:34:32.900Z"
curl -H "$AUTH" localhost:3000/api/v1/games
curl -H "$AUTH" localhost:3000/api/v1/games/gm_…
curl -H "$AUTH" localhost:3000/api/v1/predictions
curl -H "$AUTH" localhost:3000/api/v1/fantasy
websocat -H "$AUTH" "ws://localhost:3000/live?follows=league:nhl&routine=1"   # type: ping
```

To run `/native/connect` without Google, start it with stand-in credentials (`--var GOOGLE_CLIENT_ID:x --var GOOGLE_CLIENT_SECRET:x`, which only lets Better Auth build the Google URL). After `GET /native/connect?…` (keep its `sl_native_connect` cookie), stand in for Google: insert a `session` row for a local user with `created_at` now (ms) and a random `token`. Then call `/native/connect/complete` with that cookie and `better-auth.session_token=<token>.<base64 HMAC-SHA256 of token with BETTER_AUTH_SECRET>` (URL-encoded). It answers 302 to your `redirect` with `token` and `state`.

The Scheduler starts on the first request and syncs today's schedules within a minute or so; until then `/games` may be empty.
