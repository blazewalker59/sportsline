# Sportsline API v1: the Blood backend (2026-12-24)

The Blood Worker (`sportsline`) is the whole backend: auth and sessions, D1, the Durable Objects,
cron, ingest, push, `/mcp`, `/live` and every piece of application logic. The TypeScript web app
(the repo root, Worker `sportsline-web`) is a pure client.
Its server functions and SSR loaders call Blood through a Cloudflare service binding. The Mac app
keeps calling `/api/v1` with bearer tokens.

**One domain, split by path:** `/api/*` (including Better Auth's `/api/auth/*`), `/mcp` and `/live`
go to Blood; everything else goes to `sportsline-web`. Blood keeps the Worker name `sportsline`
(it owns the Durable Object namespaces). `sportsline-web` takes over the custom domains except
Blood's paths.

## 1. The web app's server functions: `/api/v1/fn/<name>`

The production web app's server functions, each answering exactly as production's own
`/_serverFn` does. That's parity-tested: 171 calls over 9 `flow-fn-*` flows, byte-identical,
databases identical after each.

- **Call:**
  - reads are `GET /api/v1/fn/<name>?data=<JSON input>` (no `data` when the function takes no
    input);
  - writes are `POST /api/v1/fn/<name>` with the JSON input as the body
    (`content-type: application/json`).
- **Auth:** the Viewer's session cookie (`better-auth.session_token`, and
  `better-auth.session_data` when present), forwarded by the web Worker. Without a session: 401.
- **The gate:** every `/api/v1/fn/*` request (reads too) must carry `x-sportsline-web:
  <SL_WEB_GATE>`.
  - `SL_WEB_GATE` is a secret set on both Workers; the web Worker adds the header over its
    service binding. It's compared in constant time.
  - Anything without it gets a plain **404**: from the public internet `fn/*` doesn't exist.
  - **Fail closed:** in production (`SL_LIVE_WRITES=1`) with no `SL_WEB_GATE` set, every
    server function is refused. Locally and in parity runs, an unset gate allows them.
  - The legacy `/_blood/fn/*` (the retired Blood web client's) is behind the same gate.
- **CSRF:** writes also need a same-origin `Origin` (the web Worker forwards the browser's).
- **Answers:**
  - success: 200 with the function's value as JSON;
  - failure: `{"error":{"message","user","status"}}`, with the HTTP status. A `UserError`
    keeps its message and status, a validation failure is the first issue's message (400), and
    an internal error is 500 "Something went wrong. Try again.";
  - **`Set-Cookie`** from Blood (Better Auth's session cache cookie, re-issued as
    production's `getSession` does) must be passed through to the browser.
- **Live writes:** Kalshi orders and cash-outs (`cashOutSingle`, `acceptCashOutQuote`,
  `approveTradeProposal`) and ESPN roster moves (`makeMove`) go to the real services, only from a
  Viewer's explicit action, exactly as production does them.
- **Removed:** `getLiveActivity`, `setLiveActivity` and `sendLiveActivityTest`
  (D-NO-LIVE-ACTIVITY). The web app drops its `/live-activity` page.

### The functions (85)

| Function | Method |
|---|---|
| `acceptCashOutQuote` | POST |
| `addFantasyLeague` | POST |
| `answerWhoHas` | POST |
| `approveTradeProposal` | POST |
| `cancelCashOutQuote` | POST |
| `cashOutSingle` | POST |
| `connectEspn` | POST |
| `connectKalshi` | POST |
| `connectSleeper` | POST |
| `connectTradeKey` | POST |
| `createApiToken` | POST |
| `deletePushSubscription` | POST |
| `disconnectEspn` | POST |
| `disconnectKalshi` | POST |
| `disconnectSleeper` | POST |
| `disconnectTradeKey` | POST |
| `dismissFirstRun` | POST |
| `ensureSportsDay` | POST |
| `getAlertLevels` | GET |
| `getApiTokens` | GET |
| `getAvailablePlayers` | GET |
| `getBetRecord` | GET |
| `getCashOut` | GET |
| `getCashOutPreview` | GET |
| `getDecidedProposal` | GET |
| `getEspnConnection` | GET |
| `getFantasy` | GET |
| `getFantasyLeague` | GET |
| `getGameDetail` | GET |
| `getGames` | GET |
| `getKalshiConnection` | GET |
| `getKalshiLinks` | GET |
| `getLeagueActivity` | GET |
| `getLeagueHistory` | GET |
| `getLeagueMatchup` | GET |
| `getMatchupDay` | GET |
| `getMatchupGames` | GET |
| `getMatchupRace` | GET |
| `getMoveOptions` | GET |
| `getMyReactions` | GET |
| `getOpsHealth` | GET |
| `getPlayDetail` | GET |
| `getPlayerDetail` | GET |
| `getPlayerPage` | GET |
| `getPredictionDetail` | GET |
| `getPredictionRecord` | GET |
| `getPredictions` | GET |
| `getPushKey` | GET |
| `getReactions` | GET |
| `getSharpHistory` | GET |
| `getSharpSlate` | GET |
| `getSleeperConnection` | GET |
| `getTeamPage` | GET |
| `getTimeline` | GET |
| `getTimelineChanges` | GET |
| `getTimelineStakes` | GET |
| `getTrading` | GET |
| `getViewerState` | GET |
| `getWhatIf` | GET |
| `getWhoHas` | GET |
| `leagueFollowables` | GET |
| `lookUpCashOut` | GET |
| `makeMove` | POST |
| `markRead` | POST |
| `openTeamGame` | POST |
| `rejectTradeProposal` | POST |
| `reorderFantasyLeagues` | POST |
| `reportClientError` | POST |
| `requestCashOutQuote` | POST |
| `revokeApiToken` | POST |
| `savePushSubscription` | POST |
| `searchFollowables` | GET |
| `setAlertLevels` | POST |
| `setChangeDisplay` | POST |
| `setEspnMoves` | POST |
| `setFantasyLeagueEnabled` | POST |
| `setFantasyLeagueWhoHas` | POST |
| `setFollow` | POST |
| `setLeagueSettings` | POST |
| `setMacAppScopes` | POST |
| `setPriceDisplay` | POST |
| `setReaction` | POST |
| `setTradeCaps` | POST |
| `syncFantasyNow` | POST |
| `syncKalshiNow` | POST |

(The method is the server function's own: `createServerFn({ method })` in production. The inputs
are production's zod schemas, mirrored in `slserver/fns.blood` (`ZField` specs).
`docs/openapi.json` will be generated from those.)

## 2. The Mac app's routes: unchanged

The 48 existing `/api/v1` routes (`/me`, `/timeline`, `/games`, `/predictions`, `/fantasy/…`,
`/trades`, `/cash-outs`, …) stay byte-identical: the 11 `parity/api/requests*.jsonl` files and the
`flow-*` flows. Bearer tokens carry scopes (`read`, `account`, `trade`, `roster`).
`GET /api/v1/live-activity` keeps its current answer.

## 3. Performance work

Optimizations go inside these functions and routes, and never change an answer (every parity
suite stays byte-identical): concurrent fan-out reads, cheaper JSON encoding, Durable Object
snapshots. Measured before and after (p50/p99, CPU ms, memory, D1 reads); results in
`docs/perf.md`.
