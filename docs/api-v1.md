# Sportsline API v1

The public JSON API, for the native client and anything else outside the web app (docs/adr/0013). Experimental. Reads: the live Timeline, a Game, the Viewer's Reactions, Predictions and their Fantasy leagues; Sharp picks; a Prediction's odds and the Record for a range; a league's race, days, other Matchups, Activity, What-if, History and Who Has?. [Actions](#actions): Follows, Reactions, the Read Marker, League order, price display and Who Has? answers; cash out and Agents' trades; ESPN roster moves. The web app runs the same handlers through its server functions.

Base URL: `https://sportsline.dev` (locally `http://localhost:3000`). Domain words (Scope, Follow, Sports Day, Game Milestone…) are as CONTEXT.md defines them.

## Auth

Every endpoint needs a signed-in Viewer, one of:

- **API token** (native clients): `Authorization: Bearer sl_…`. A native app gets a **device token** from [Sign in with browser](#sign-in-with-browser-nativeconnect); an Agent's token from the Agents page (docs/adr/0007) works too, for reads. Device tokens work on `/api/v1` and `/live` only (`/mcp` refuses them) and are listed under "Mac and iPhone apps" on the Agents page, where the Viewer switches their [scopes](#scopes) and can revoke them.
- **Session cookie** (the web app): Better Auth's cookie, as the browser already sends it. Reads only: a POST with the cookie is a 403 `forbidden`.

If an `Authorization` header is sent, it alone decides: a bad or revoked token is a 401 even with a valid cookie. An Agent's token may make 60 requests a minute across `/api/v1` and `/mcp`. A native app's may make 180, at most 60 of them actions (POSTs). Past that, a 429 with `Retry-After` (seconds).

## Sign in with browser: `/native/connect`

How a native app signs in, in the shape of RFC 8252: over loopback for the Mac app, and with a [one-use code](#from-an-iphone) for the iPhone app. It looks like the web app's own Google sign-in: there's no Sportsline consent page.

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
   http://127.0.0.1:<port>/callback?error=not_invited&state=<state>     no account, and not on the sign-up list (docs/adr/0023)
   ```

   Keep the token in the Keychain and send it as `Authorization: Bearer`. The app's listener should answer the browser with a small "You're signed in, return to the app" page.

The request is kept in a signed, HttpOnly cookie for **5 minutes**, completes **once**, and only with a session made after it started; past those, the browser shows a short "start again from the app" page (no redirect). A Viewer has at most 10 devices signed in, Macs and iPhones together: an eleventh signs out the least recently used. An app signs itself out with [`POST /sign-out`](#account-account); the Viewer can also revoke it on the Agents page. A revoked token is a 401 at once, and its `/live` sockets close with code 4401. An app nobody has used for 180 days is signed out; every request starts that again.

### Sign in with Apple

`POST /native/connect/apple`, `application/json`, when `apple` is true below (docs/adr/0026): `{identityToken, authorizationCode, nonce, firstName?, lastName?, name?}`. `nonce` is the app's own 32 random bytes (base64url); Apple's request gets its SHA-256 in lower-case hex. `name` is the device's.

- 200 `{"token": "sl_…"}`, a device token like any other.
- 400 `invalid_sign_in`: not Apple's, not for this app, over ten minutes old, or used already.
- 403 `not_invited`, with the `email` to give the owner: no account, and not on the sign-up list (docs/adr/0023).
- 404 where it isn't offered; 429 `rate_limited`; 405, 413 (over 12 KB), 415, 500.

### The demo

`POST /native/connect/demo`, `application/json`, when `demo` is true below (docs/adr/0027): `{username, password, name?}`. 200 `{"token": "sl_demo_…"}`; 400 `invalid_sign_in`; 404 when it's switched off; 429. Its answers are made up, in the same shapes, `/viewer` has `"demo": true`, and whatever would reach a real service is a 403 `demo` whose `message` can be shown as it is.

### What this server offers

`GET /native/connect/options`, signed out: `{ demo, apple, deleteAccount, privacyUrl, termsUrl, supportUrl }`. Each of the first three says whether to show that button; a URL is null while its page isn't published. A 404 or no answer means none of them.

### From an iPhone

An iPhone app can't keep a listener while Google is on screen. It opens the system's sign-in sheet (`ASWebAuthenticationSession`, iOS 17.4 or later) and gets back a code only it can use (PKCE, RFC 7636).

1. The app makes a random `state` and `code_verifier` (32 random bytes each, base64url), keeps both in memory, and opens:

   ```
   GET /native/connect?redirect=<redirect>&state=<state>
       &code_challenge=<base64url(SHA-256(code_verifier))>&code_challenge_method=S256[&name=<device name>]
   ```

   `redirect` is exactly one of these. Anything else, a missing or malformed challenge, or a challenge with a loopback `redirect` is a 400 page.

   - `https://sportsline.dev/native/connect/done`: iOS hands it only to the app that `/.well-known/apple-app-site-association` names. That file is served once `IOS_APP_IDS` is set (wrangler.jsonc), and is a 404 until then.
   - `sportsline://native/callback`: for when iOS can't confirm the first.

2. Google as above, then a 302 to `<redirect>?code=<code>&state=<state>&end=1`, or `?error=access_denied&state=<state>&end=1` (`error=not_invited` as above). Read them by name and ignore the rest. The address may arrive with a `#` on its end, which WebKit carries over from Google's redirect: drop any fragment before reading it. `end` is there so that an app that doesn't still reads `state` whole.
3. The app checks `state`, then redeems the code from its own network stack within **60 seconds**:

   ```
   POST /native/connect/token
   content-type: application/json
   {"code": "…", "code_verifier": "…", "state": "…"}

   200 {"token": "sl_…"}
   400 {"error": {"code": "invalid_code", "message": "This sign-in has expired. Start again."}}
   ```

   The first attempt spends the code, right or wrong. Every code that doesn't work gets that same 400; so does a retry after a lost answer, so start the sign-in again rather than retrying. Also 405, 413 (over 2 KB), 415, and 429 `rate_limited` with `Retry-After` (30 a minute per address; the code isn't spent).

`state` is in the address that opens the sheet, so treat it as a check, not a secret. The verifier is the secret: it's sent only in step 3.

## Responses

JSON, `cache-control: no-store`. Answers may gain fields within v1: ignore fields you don't know. Times are ISO 8601 UTC strings; Sports Days are `YYYY-MM-DD` (the day rolls over at 6am Eastern).

Errors are always:

```json
{ "error": { "code": "bad_request", "message": "scope: Unknown scope" } }
```

| Status | `code` |
| --- | --- |
| 400 | `bad_request`: a parameter failed validation (the message names it), a missing `Idempotency-Key`, or an action refused (the message says why, in words to show the Viewer) |
| 401 | `unauthorized`: no or bad credentials; `WWW-Authenticate: Bearer realm="sportsline"` |
| 403 | `missing_scope`: the token lacks `error.scope` (`account`, `trade` or `roster`); the message says what to switch on |
| 403 | `forbidden`: an action from an Agent's token or the session cookie (actions take a device token) |
| 404 | `not_found`: no such endpoint, Game, Fantasy league, cash out or quote |
| 410 | `not_found`: a Live Activity card that's over |
| 405 | `method_not_allowed`: see `Allow` |
| 409 | `price_moved`: the market moved under a cash out; nothing was sent. Quote again |
| 409 | `landing_changed`: a roster move would land on another day than the one sent; `error.landsOn` is the new one. Nothing was sent |
| 409 | `player_locked`, `lineup_changed`: a lineup change's Player locked, or ESPN's lineup isn't the one shown. Nothing was sent |
| 409 | `quote_expired`: the quote ran out; nothing was sent. Quote again |
| 409 | `idempotency_in_progress`: the first request with this key is still running; retry with the same key (`Retry-After: 1`) |
| 422 | `idempotency_mismatch`: the key was used for a different request (or a roster move's `moveId`, for a move in another league) |
| 429 | `rate_limited`: see `Retry-After` |
| 500 | `internal`: reported on our side; try again (with the same `Idempotency-Key`) |

JSON Schemas for every answer, the `/live` frame, the error and each endpoint's input are in [`api/schema/`](../api/schema) (draft 2020-12, named types under `$defs`). Whole numbers (scores, `sequence`, ranks, ESPN ids, counts and pages) are `integer`; money, chances and Fantasy points are `number`. Regenerate with `bun scripts/export-api-schema.ts`.

## Endpoints

### `GET /api/v1/viewer`

Who the Viewer is and what every client shows the same way. Schema: `viewer.response.json`.

```json
{ "viewer": { "id": "…", "name": "…", "image": null, "email": "…" },
  "follows": [ { "follow": { "kind": "team", "teamId": "tm_…" }, "label": "Phillies", "detail": null, "league": "mlb", "logoUrl": "…" } ],
  "readAt": "2026-12-05T22:34:32.900Z",
  "leagues": { "order": ["nfl", "nba", …], "hidden": ["cbb"] },
  "priceDisplay": "cents",
  "scopes": { "default": "following", "tabs": […], "leagues": […] },
  "device": { "name": "Studio Mac", "scopes": ["read", "account"] } }
```

`leagues.order` is the League row's order and `leagues.hidden` the Leagues left out of All. `follows[].follow` is a `ViewerFollow`: `{kind:"league",league}`, `{kind:"team",teamId}` or `{kind:"player",playerId}`. `priceDisplay` is how the Viewer reads Kalshi prices: `cents` (61¢) or `multiplier` (1.6×). `scopes` is [`/timeline/scopes`](#get-apiv1timelinescopes)' answer. `device` is the app asking: its name on the Agents page and what its token [may do](#scopes) now, so an app can show cash out or roster moves as off before they're tried. It's null for an Agent's token or the session cookie.

### `GET /api/v1/me` (deprecated; Sunset 2027-02-01)

The web app's ViewerState: `/viewer`'s `viewer`, `follows`, `readAt`, `leagues` and `priceDisplay`, plus the web's `firstRunDone`, without `scopes`. Unchanged and still served for Mac builds already installed (16 and before boot from it), with `Deprecation`, `Sunset: Mon, 01 Feb 2027 00:00:00 GMT` and `Link: </api/v1/viewer>; rel="successor-version"` on every answer. Use `/viewer`. Schema: `me.response.json`.

### `GET /api/v1/timeline`

One page (up to 100 items, newest first) of a Sports Day's Timeline for a Scope. Schema: `timeline.response.json`.

| Query | |
| --- | --- |
| `scope` | **Required.** `all`, `following`, `predictions`, `fantasy`, `league:<league>` (`league:nfl`), `game:<gameId>`, `prediction:<predictionId>` or `matchup:<leagueId>`. The server turns it into Follows from what it knows of the Viewer, exactly as the web app's Timeline does: Following is their Follows; All is every visible League in their order, with college (`cfb`, `cbb`) only as the Games and Teams they opted into (an open Prediction's Game, a followed Team); a college League likewise; Predictions is the Games their open Predictions depend on; Fantasy the Players starting on either side of their Matchups. Narrowed: one of their Predictions (any status) covers the Players its Player Legs are about and the whole Game of every other Leg; one league's Matchup (on, with a Matchup) the Starters on either side. One they don't have covers nothing. |
| `follows` | **Removed** (was: Follows built on the client). Answered 400 `bad_request` ("follows= is no longer taken: send scope="). |
| `includeRoutine` | `true`/`1` to include Routine Plays for League and Game Follows (the web app always does; Highlights is a client filter). Team and Player Follows always include them. |
| `sportsDay` | `YYYY-MM-DD`; default today's. |
| `before` | Cursor: the previous page's `nextBefore`, exactly as it came: it isn't a time, and its form may change. |

`nextBefore` is null on the last page. Each item carries its [Reactions](#reactions-on-items). Each page also says how it was read:

- `follows`: the Follows the Scope resolved to (`league:nfl,team:tm_x,game:gm_y`, and `fantasy:pl_a|pl_b` for Fantasy). Keep a `/live` upsert in this Timeline when these cover it (the rules in CONTEXT.md, "Follow": a Team covers its Games' items, a Player the Plays naming them, a League or Game every item but Routine Plays unless asked for).
- `scope`: the Scope asked for.
- `setup`: what the Scope needs before it shows anything, with no items until then: `following` (no Follows yet), `predictions` (no Kalshi link; also `prediction:`), `fantasy` (no ESPN or Sleeper link; also `matchup:`), `fantasy-matchups` (linked, no Matchup this week). Null otherwise. Say so and point the Viewer to the web app, as the web's Timeline does.
- `hasStakes`: the Viewer has a Fantasy Starter (either side) or a pending Leg on a Player, so "Mine" has something to keep. Each item carries its [Stakes](#stakes).
- `hasOutlook`: the Viewer has a Stake or an open Prediction on a Game, so there's an [Outlook](#get-apiv1outlook) to offer. Wider than `hasStakes`: a Team to win names no Player.
- `cursor`: the [catch-up](#catch-up-get-apiv1timelinechanges) cursor as the page was read; every change up to it is in the page.

### Stakes

What the Viewer has riding on the Timeline (CONTEXT.md, "Stakes"), computed on the server from their Fantasy Matchups (once a provider is linked) and open Predictions (once Kalshi is), as they stand when read, by the web's one rule (`src/lib/timeline/stakes.ts`). No client indexes Lineups or Legs itself.

- A `/timeline` page's items, and `/timeline/changes` upserts, carry `stakes`: null when the play moves nothing, else `{ affectsMe, fantasy, legs }`. `fantasy` is `{ side: "mine" | "opponent", names }`: the Starters it named, by surname, each once; the Viewer's own when it named any (★ Your starter), else their opponents' (Milestones: none). `legs` are their open Predictions' pending Legs on a Player it names: `{ prediction: { id, title, kind }, leg: { title, playerName, progress, status } }`, `progress` its count as read. `affectsMe` ("Mine"): it named one of their own Starters, or moved a Leg.
- `/games` and `/timeline/changes` Games carry `stakes`: `following` (their Follows cover it), `prediction` (an open Prediction's Leg is on it), `fantasy` (a Starter, either side, plays for one of its teams), in that order.
- `/live` is one socket for everyone, so its upserts and Games carry no `stakes` (absent, not null). Keep the `stakes` you hold for a revised item or an updated Game; for a new item that names a Player (while `hasStakes`), ask:

#### `GET /api/v1/timeline/stakes?items=<id>,<id>…`

Up to 100 item ids. `{ hasStakes, items: [ { id, stakes } ] }`, `stakes` as on a page; ids not found are left out. Schemas: `timeline-stakes.input.json`, `timeline-stakes.response.json`.

### `GET /api/v1/outlook`

What the Viewer still needs of the Games on now (CONTEXT.md, "Need"), from what's stored: their open Predictions' Legs (while Kalshi is linked) and Fantasy Matchups (while ESPN or Sleeper is). Schemas: `outlook.input.json`, `outlook.response.json`. `?scope=` takes what the Games tab stands for: `all` (the default), `following` or `league:<league>`; any other Scope is a 400.

`{ asOf, stakes, games, next }`. Every figure is ready to show ("6 more", "19 of 25 pts", "Up 5–4"): clients work nothing out, so web, Mac and iPhone say the same for the same moment.

- `stakes`: what the Games below are for, each as it stands overall: Combos, then Matchups, then single Predictions.
- `games`: each live Game (delayed included) with something at stake, in the order they started, which doesn't change as counts move. `lines` are what's still needed, conflicts first (the board shows three); `predictions` and `matchups` are the whole of it, for the Game's own page; `conflicts` are both sides of each, named by a line's or Leg's `conflict`.
- `next`: up to five things to come, for when nothing is live.
- `staleSince`, on anything that can be old: when it was last true. A price or Matchup over five minutes old, or a live Game nothing has been heard of for 25. Null while it's fresh. Show the age, not the figure alone.

A Leg that is hit, lost or settled in between isn't listed, and nor is anything of a Combo with a Leg lost, or one held against (No). A count that isn't known yet has a null `figure` and its chance in `detail`, never a 0. `/live` is one socket for everyone and doesn't carry this: ask again, at most every few seconds, when a Game with a `prediction` or `fantasy` stake changes.

### `GET /api/v1/timeline/scopes`

The Viewer's Timeline tabs, as the web's navigation shows them. Schema: `timeline-scopes.response.json`.

```json
{ "default": "following",
  "tabs": [ { "tab": "following", "scope": "following", "label": "Following", "setup": null },
            { "tab": "all", "scope": "all", "label": "All", "setup": null },
            { "tab": "predictions", "scope": "predictions", "label": "Predictions", "setup": "predictions" },
            { "tab": "fantasy", "scope": "fantasy", "label": "Fantasy", "setup": null } ],
  "leagues": [ { "scope": "league:nfl", "league": "nfl", "label": "NFL" }, … ] }
```

`default` is where the Timeline opens (Following for a Viewer who follows anything). `tabs` are always the four, in the nav's order; `setup` as on `/timeline`. `leagues` is the League row under All: the Viewer's order, hidden Leagues left out. Each `scope` is what `/timeline?scope=` takes.

### `GET /api/v1/games`

Every Game on a Sports Day (`?sportsDay=`, default today's), by start time, with score, Situation and what the Viewer has riding on it ([`stakes`](#stakes)). Schema: `games.response.json`.

A live Game's `situation` is `{ segmentLabel, detail }`, `detail` tagged by `league` (`SituationDetail` in the schema):

| `league` | `detail` |
| --- | --- |
| `mlb` | `outs`, `balls`, `strikes`, `onFirst`/`onSecond`/`onThird` (booleans), `batter`, `pitcher` (names) |
| `nfl`, `cfb` | `downDistance` ("3rd & 4 at KC 38"), `possession` (the team's abbreviation) |
| `nba`, `cbb` | `onCourt`: Player ids on the court (absent at halftime) |
| `nhl` | `strength` ("BOS power play (5 on 4)", "5 on 5"), `intermission` |

### `POST /api/v1/sports-days/{sportsDay}/ensure`

A past Sports Day has no Games until someone opens it. Call this when the Viewer goes to one: if none are stored, each League's schedule is read from its Source and finished Games start backfilling. An action like the [others](#actions): a device token with `account`, and an `Idempotency-Key` (a fresh one each time the day is opened). Schema: `sports-day.response.json`.

```json
{ "games": 14, "loading": true }
```

`games` is how many the day has now. `loading` means they were stored just now: read `/timeline` and `/games` again after about 3, 8, 15 and 30 seconds, as the web does, while their Plays arrive. False means there's nothing to wait for. Safe to call for any day: one already stored costs no Source call, and a day with no Games is remembered for 24 hours. Today, days ahead and days more than 30 days back answer `{ "games": 0, "loading": false }` whatever they have. It can take a few seconds.

## Items

A `TimelineItem` (on `/timeline`, `/games/{id}` and `/live`) is a Play, a Game Milestone (`kind: "milestone"`) or an Overturn (`kind: "overturn"`). Besides its facts:

- `headline`: the big line the web shows on its card, so clients needn't map `playType`: a Scoring Play's or Overturn's ("Touchdown", "Pick six", "Home run", "RBI double", "Power-play goal", "Three-pointer", "Overturned"), a Notable Play's short lead ("Sack", "36 yards", "Stolen base", "Fight"), else null.
- `summary`: a Scoring Play's or Overturn's short "who did what" ("Mahomes → Kelce · 23 yds", "Judge homers"), else null.
- `detail`: the Play's League-specific detail, tagged by `league` (`PlayDetail` in the schema); null for Milestones. `mlb`: `event`, `rbi`, `outs`, `basesBefore`/`basesAfter` (`{first, second, third}`: names or null), `pitches` (each with `type`, `mph`, `call`, `px`/`pz`, the count after), `hit` (`exitVelocity`, `launchAngle`, `distance`, `trajectory`). `nfl`/`cfb`: `type`, `yards`, `down`, `distance`, `before`/`after` (down and distance), `isPenalty`, `isTurnover`, `drive`. `nba`/`cbb`: `type`, `points`, `shot`, `x`/`y`. `nhl`: `shotType`, `strength`, `zone`, `x`/`y`, `reason`, `penalty` (`{infraction, minutes}`), `shotsOnGoal`. Any League: `credits` (`[{id, credit}]`, Players credited without being named). Fields are optional (older items may lack newer ones), and more may appear.
- `revisedAt` and `revisedFacts`: `revisedAt` is when a Revision last changed anything at all, which is most Plays, so don't show it. `revisedFacts` lists what changed that's worth a mark: `score` (its points), `result` (its result or type), `yards`, `players` (who made it). Each is against what was first reported; a fact filled in late doesn't count, nor does an added tackler or assist, wording or the clock, and a fact changed back leaves the list. Empty when none, and for Plays from before this field; absent from older servers. Ignore values you don't know: more may come.
- `stakes`: what it did for this Viewer ([Stakes](#stakes)): on `/timeline` pages, `/timeline/changes` and `/timeline/stakes`; absent on `/live` and elsewhere.

### `GET /api/v1/games/lines?games=<id>,<id>…`

How these Games' scores went (1 to 40 of them), to draw who led and by how much without reading their Plays: `{ games: [{ gameId, scores }] }`. `scores` are `[sequence, segmentLabel, away, home, plays]` in Game order: the first and last Play at each score (in baseball, in each half-inning at each score), so a quiet stretch can be told from Plays that are missing. `plays` is how many Plays the entry stands for (the first of a stretch, all but its last; else 1), so a Source's slip can be told from a score many Plays agree on. Overturned Plays are left out, and a Game with no Plays yet isn't in the answer. The same for every Viewer. Ask once for what's on screen, then keep up from `/live`; an older server answers 404. Schemas: `game-lines.input.json`, `game-lines.response.json`.

### `GET /api/v1/games/{gameId}`

Game Detail: the scoreboard, the box score (or null) and every Play and Game Milestone in Game order, each with its [Reactions](#reactions-on-items). 404 if there's no such Game. Schema: `game-detail.response.json`.

### Reactions on items

A `/timeline` page's and Game Detail's items each carry `reactions` (`ItemReactions`), the same tallies the web's Timeline shows under a bubble:

```json
"reactions": { "counts": [ { "emoji": "🔥", "count": 2 }, { "emoji": "😱", "count": 1 } ], "mine": "🔥" }
```

`counts` is most first (ties in the picker's order, 🔥 😱 😭 💀 🐐 👏), emojis no one chose left out; `mine` is the Viewer's own, or null. An item no one reacted to has `{"counts":[],"mine":null}`. `reactions` is **absent** where it isn't read: a `/live` upsert, a [`/timeline/changes`](#catch-up-get-apiv1timelinechanges) upsert, `/reactions` entries, and the entity screens' items (`/plays/{id}`, `/players/…`, `/teams/…`). On an upsert, keep the `reactions` you already have for that `id`. Friends' Reactions don't arrive over `/live`; the web refreshes them every 30 seconds, so refetch the page about as often to keep counts current.

### `GET /api/v1/reactions`

The Viewer's own Reactions, newest first, 50 a page, each with its Play: the web's Reactions screen (group by `item.sportsDay`). `{ reactions: [{item, emoji, reactedAt}], nextBefore }`; pass `?before=<nextBefore>` for the next page. Schema: `reactions.response.json`.

### `GET /api/v1/predictions`

The Predictions screen's main view: the Viewer's Kalshi link and their Predictions (every open one, then the last 100 settled), each with its chance, value, last day's odds and Legs (with each Leg's Game and Progress). Schema: `predictions.response.json`.

A Leg's `status` is `pending`, `won` or `lost`. One that settled in between (a Player who never played) is over but neither: it stays `pending`, with `settled: "between"`, and its `chance` is what it settled at for the Viewer's side (0.73 pays 73% of the Combo). Don't show it as still to play.

An open, priced Prediction has `pricedAt`: when its `chance` and `value` were read from Kalshi. They're read about once a minute while someone is connected. When Kalshi can't be read the last ones stay, and `history` gains no points, so past five minutes say how old they are ("Odds 8m ago") rather than "now".

`status` is `open`, `settled` or `closed`: sold in full before its market settled. A closed one has no `result` (it neither won nor lost), its `pnl` is what the sale made or lost after fees, and `settledAt` is when the last of it was sold; `pnl` is null for the few minutes until Kalshi lists the sale. `sold` is how many contracts were sold early, when any were, so a `settled` one with it was partly sold. `contracts` and `cost` count everything bought, and `payout` everything that came back: sales and settlement, before fees.

`linked` is false (and `connection` null, `predictions` empty) until the Viewer links a read-only Kalshi key in the web app: say so and point them there. `connection.status` is `error` (with `lastError`) when the key stopped working.

### `GET /api/v1/predictions/record`

Every Prediction the Viewer has made, compactly, for their Record (the web app builds the Record's ranges and calibration on the device from this, src/lib/kalshi/record.ts). `{ linked, record }`. Schema: `prediction-record.response.json`.

### `GET /api/v1/fantasy`

The Viewer's ESPN and Sleeper links and their Fantasy leagues in their order, each with its stored Matchup (both Lineups, scores, projections; category leagues' categories). Schema: `fantasy.response.json`.

`linked` is false (`espn` and `sleeper` null) until the Viewer links ESPN or Sleeper in the web app. A league with `enabled: false` is one they've turned off; `matchup.asOf` says how old its scores are.

A league has `guard` when a Starter of the Viewer's is out and can still be replaced (docs/adr/0019): `{period, locksAt, out: [{espnId, name, slot, injury, locksAt, in}]}`, `in` being who can start for them or null. Left out otherwise, and once it's 10 minutes old or locked. Its Alert opens `/?scope=fantasy&matchup=<leagueId>&lineup=<period>`: read the Lineup again before showing anything.

`bigNights` are the Available players having a Big night (docs/adr/0021), three at most and usually none. Each names the league it's for (`leagueId`, `leagueName`), and has the `player` as the Players tab lists them (`waivers`: claim, not add), their `game` as it stands, and three `figures` ready to show: `{label, value, normal}`. To add one, see [Roster moves](#roster-moves-roster). One that's gone from the list is no longer available, or ESPN hasn't said so lately. Absent from an older server.

### `GET /api/v1/fantasy/{leagueId}`

One league's page: the league with its Matchup, its Standings and its Scoring leaders. 404 if it isn't one of the Viewer's leagues. Schema: `fantasy-league.response.json`.

### `GET /api/v1/fantasy/{leagueId}/players`

A league's Available players (free agents, and ESPN's waiver Players), browsed as the web's Players tab browses them: the same search, position filter, tables, column sort and pages of 50 (src/lib/fantasy/availableView.ts runs for both). Read from ESPN or Sleeper while the Viewer looks, never stored; scope `read`. 404 if it isn't one of the Viewer's leagues; 400 if the provider can't be read. Schemas: `fantasy-players.input.json`, `fantasy-players.response.json`.

| Query | |
| --- | --- |
| `q` | Search: every word must start a word of the Player's name or Team (`luka don`, `lal`). |
| `position` | A label from `positions` (`PG`, `OF`); anything else is all positions (`position: null` in the answer). |
| `who` | `available` (default) or `all`: rostered Players too, each with `rosteredBy`. Ask for `all` only if you show whose they are and offer no add for them. |
| `span` | `season` (default) or `recent` (ESPN's last 15 days, when `recentLabel` is set): which stats `cells` and sorting use. |
| `sort`, `flipped` | A column `key` to sort each table by, best first (lowest first for a `reverse` column); `flipped=1` the other way. A table without that column keeps the list's order (`sort: null`). |
| `offset`, `limit` | Rows to skip and show **per table** (default 0 and 50, `limit` up to 300). `more` says another page has rows. |

Players come most rostered first on ESPN (`order: "owned"`), by this week's projection on Sleeper (`"projected"`). There's one table, or baseball's `Batters` and `Pitchers`, each with its `columns` (`key`, `label`, `reverse`), its `total` before paging, and its page of Players. Each Player carries `cells`, the strings the web shows in each column for that `span`, and `waivers`. 

With `who=all`, a Player on a team has `rosteredBy: {teamId, team, mine}`: the Fantasy team that has them, not their real one (`team` is null when its name isn't known). Anyone without it is available. `rosteredMissing: true` says ESPN gave the available Players and not the rostered ones: don't take someone's absence, or the list, as everyone. An older server ignores `who` and answers without a `who` of its own.

To add one, see [Roster moves](#roster-moves-roster): `kind: "claim"` when `waivers` is true, else `"add"`, with `add: {espnId, name}`.

Linking Kalshi, ESPN or Sleeper stays in the web app.

### `GET /api/v1/sharp`

Today's Sharp picks (docs/adr/0006), or the latest slate before today (before 10am Eastern, yesterday's): `{ day, picks }`, picks by `rank`, or `null` before the first slate. The same for every Viewer; re-checked through the day (`currentPrice`, `currentEdge`, `checkedAt`), so read it again every few minutes. Schema: `sharp.response.json`.

A `single` has its `marketTicker`, `side` and `marketKind`; the day's `combo` (at most one) has `legs` and `worthItUnder` instead. `grade` is `strong` (3+ points of edge), `edge` (1–3) or `thin` (under 1). `form` is the Teams' recent form (`lean` in points, negative against the pick). The web's "Open in Kalshi" goes to the pick's Game: `https://kalshi.com/markets/<series>/<slug>/<event>`, where `series` is the ticker's first part with a trailing `SPREAD`/`TOTAL` made `GAME`, `event` that plus `-` and the ticker's second part, and `slug` the lowercased `gameTitle` with accents and punctuation dropped and spaces as `-` (`game` when there's no `gameTitle`): src/lib/sharp/view.ts.

### `GET /api/v1/sharp/history`

Every pick so far, compactly (`id`, `day`, `kind`, `grade`, `price`, `fair`, `closingPrice`, `result`), newest day first, for the picks' track record (the web builds it on the device). Schema: `sharp-history.response.json`.

On-demand trend picks (docs/adr/0009) are an Agent's `find_bet` over `/mcp`, not a web screen: there's no endpoint for them here.

### `GET /api/v1/last-night`

Last night: the Sports Day before today, `sportsDay`, for this Viewer.

- `eventful`: something happened in it. `dismissed`: its card was put away, on any device. `cardUntil`: when the card goes by itself, the day's first Game or noon Eastern. Show the card when it's eventful, not dismissed and not yet `cardUntil`, from 6am Eastern.
- `predictions`: null without a Kalshi link. `rows` are the ones that settled, each with its `title`, `note`, `outcome` and `pnl` after fees; `total` is null while one sold isn't priced yet.
- `matchups`: null without a Fantasy league. `was` is the score before the night's first Game and `moved` whether it changed, both null when it wasn't read then: say nothing of it, don't guess. `categories` is null in a points league.
- `moments`: up to four Plays certain to have decided one of its `predictions`, by the score alone.

Schema: `last-night.response.json`.

### `POST /api/v1/last-night/dismiss` (`account`)

`{ "sportsDay": "2026-12-27" }`: put that night's card away on every device. It only moves forward, and no further than last night. Answers with the day it took. Schemas: `last-night-dismiss.input.json`, `last-night-dismiss.response.json`.

### `GET /api/v1/predictions/{predictionId}`

One Prediction's odds and what moved them, as the web's Prediction sheet draws them: `history` (the Viewer's side's chance, a point a minute, oldest first; a settled one ends at 1 or 0), `entryChance` (what they paid per contract) and `moves` (up to 60 Scoring Plays in its Games, each with its `headline`, `description` and the scoring team's abbreviation and `color`). A win, or one cashed out at a profit with none of it left, also has `share` once its profit is certain: its image to share (docs/adr/0020) as `post` (1080×1350) and `story` (1080×1920), and `hiddenPost` and `hiddenStory` with no money on them. Each is a `width`, `height`, `background` and `marks` to draw in order from the top left: a `box`, or `text` whose `y` is its baseline (its capitals' middle with `middle`), shrunk to fit `maxWidth`, `tracking` in ems. Else it's null. 404 if it isn't one of theirs. Schemas: `prediction-detail.input.json`, `prediction-detail.response.json`.

| Query | |
| --- | --- |
| `window` | `life` (default; the sheet's): since it was made, to its settlement or now. `day`: its last 24 hours (the card's line, as `/predictions`' `history`). |

The web opens the chart on the latest burst of action and scans the rest in an overview underneath (src/components/charts/timeWindow.ts): that's drawing, done on the device from `life`.

### `GET /api/v1/predictions/{predictionId}/links`

Where to send "Open in Kalshi": `{ market, portfolio, legs }`. Open `market` when it's set, else `portfolio`. Schema: `prediction-links.response.json`.

- `market`: a single's event page; null for a Combo, or when Kalshi couldn't say which series the event is in.
- `portfolio`: the Viewer's portfolio, where a Combo lives.
- `legs`: each Leg's event page by its `eventTicker`; one that couldn't be read is left out.

An event's series is read from Kalshi the first time anyone asks and remembered, so this can take a moment: draw the Prediction without waiting for it. Don't build these from the ticker: its first part isn't guaranteed to be the series. 404 if it isn't one of theirs.

### `GET /api/v1/predictions/record/summary`

The Viewer's Record for a range, built as the web's Record view builds it on the device from `/predictions/record` (src/lib/kalshi/record.ts and recordRange.ts run for both): totals, streak, by sport, market and Combo size, Legs, near misses, the trend's `days` and the `insights` in the words the web shows, plus the calibration ("Are you beating the odds?"). `linked: false` (and an empty Record) until Kalshi is linked. Schemas: `prediction-record-summary.input.json`, `prediction-record-summary.response.json`.

| Query | |
| --- | --- |
| `range` | `7d` (default), `30d`, `all` or `custom`: the web's switch. `7d` and `30d` count back from now. |
| `from`, `to` | `custom`'s first and last days, `YYYY-MM-DD`, in `tz`, both included (default: the last 14 days, as the web). |
| `tz` | The Viewer's IANA zone (default `UTC`): custom days and the trend's `days` are in it. Send the Mac's. |

`range` echoes what was counted: `from` inclusive, `to` exclusive (ISO, null when open). A Record with `totals.count` 0 is "No predictions in this range."

### `GET /api/v1/fantasy/{leagueId}/race`

Both sides' points over the current matchup period, oldest first (`[{at, mine, opponent}]`), for the Matchup sheet's race chart (points leagues; a point whenever the score moved, or every 10 minutes). Empty before a Matchup is stored. Schema: `fantasy-race.response.json`.

### `GET /api/v1/fantasy/{leagueId}/day?scoringPeriod=<n>[&teamId=<n>]`

One day of a category Matchup (ESPN), for stepping through its `days` (`Matchup.days`): its `categories` and both sides' lineups for that day, or `null` when ESPN has none. `teamId` is another Matchup's left team (from `Matchup.others`); the Viewer's by default. Read from ESPN while the Viewer looks; a past day doesn't change. 400 with words to show if ESPN can't be read. Schemas: `fantasy-day.input.json`, `fantasy-day.response.json`.

### `GET /api/v1/fantasy/{leagueId}/schedule`

The pro Games on every day of the league's Matchup, days to come included: `{teams, days, averages}`. `days` has one entry for each of `Matchup.days` (a football league's only one is its week, with `sportsDay` null), each with its `games` (`away` and `home` are ESPN's pro team ids, as `LineupPlayer.proTeamId`; `tbd` when only the day is known), so a Player whose Team isn't in a day has no Game then. `teams` has our Team for each. `averages` is a basketball category league's rostered Players' season averages by `espnId`, in `dayStats`'s stat ids; null elsewhere, or if they couldn't be read. It's ESPN's schedule, kept for an hour: for a Game that's on, over or postponed, `/games` is right. 400 with words to show if it can't be read. Schema: `fantasy-schedule.response.json`.

### `GET /api/v1/fantasy/{leagueId}/matchups/{teamId}`

Another Matchup in the league, in full (both Lineups, as `Matchup`): `teamId` is its left team in `Matchup.others`. Read from ESPN or Sleeper now, never stored; the web re-reads it every 2 minutes while its sheet is open. 404 if it isn't one of the league's Matchups this week. Schema: `fantasy-matchup.response.json`.

### `GET /api/v1/fantasy/{leagueId}/activity`

The league's latest moves (up to 50, newest first), read from ESPN or Sleeper while the Viewer looks: adds, drops, waiver claims (`bid`, the winning FAAB bid, and the competing `claims`) and trades, with `teams` to name each `teamId`. Schema: `fantasy-activity.response.json`.

### `GET /api/v1/fantasy/{leagueId}/what-if`

A football points league's What-if standings: each team's record had it started its best lineup each finished week, points left on the bench, and the losses a best lineup (`flips`) or one swap (`oneMoveFlips`) would have won. `null` for any other league. Finished weeks are read once and kept. Schema: `fantasy-what-if.response.json`.

### `GET /api/v1/fantasy/{leagueId}/history`

The league's History over every season its provider keeps: champions, every manager's all-time record, the Viewer's rivals head to head, and the records (highest, lowest, blowout, closest; points seasons only). `missing` lists seasons the provider wouldn't answer for. Schema: `fantasy-history.response.json`.

Each Fantasy read above is 404 for a league that isn't the Viewer's, and 400 (in words to show) when ESPN or Sleeper can't be read.

### `GET /api/v1/who-has`

A Who Has? encounter to offer now, across the Viewer's leagues (fresh: under 48 hours since the Player's injury news; unanswered; from a league they show and opted into Who Has?), picked at random, and their record: `{ encounter, record: {right, answered} }`, `encounter` null when there's none. The web asks once each time it opens and never again mid-visit. Answer it with [`POST /who-has/{id}/answer`](#account-account). Schema: `who-has.response.json`.

## Actions

The same actions as the web app, through the same functions with the same validation (docs/adr/0013, "Actions from native"). All are `POST` with a JSON body (`content-type: application/json`, at most 16 KB), from a **device token** holding the endpoint's scope. Input schemas are `*.input.json` in `api/schema/`.

### Scopes

| Scope | What | A new device |
| --- | --- | --- |
| `read` | every `GET` above | on |
| `account` | Follows, Reactions, Read Marker, League order, price display, Who Has? answers, Alert levels | on |
| `trade` | cash out; Agents' trades (list, approve, reject) | **off** |
| `roster` | ESPN roster moves and lineups | **off** |

The Viewer switches `trade` ("Can cash out") and `roster` ("Can make roster moves") on or off per device on the Agents page, in the web app. Nothing on `/api/v1` changes a token's scopes. Without one: 403 `{"error":{"code":"missing_scope","scope":"trade","message":"…"}}`; show the message (it says where to switch it on).

### Idempotency

Every POST needs an `Idempotency-Key` header: 8–200 of `A–Z a–z 0–9 _ . : -` (a UUID). Make a fresh key for each action the Viewer takes, and send the **same** key when retrying it (a timeout, a lost connection, the app relaunching mid-request).

- The first request with a key runs. Its answer (success or refusal: a bad request, `price_moved`, `quote_expired`, …) is kept for **24 hours**; a retry with the same key and the same body gets that answer back, with `Idempotent-Replayed: true`, and nothing runs again.
- A retry while the first is still running: 409 `idempotency_in_progress`, `Retry-After: 1`.
- The same key with another endpoint or body: 422 `idempotency_mismatch`.
- Not kept, so retrying with the same key runs it again: a 500, and a 400 that says Kalshi or ESPN didn't answer or another move in the league is still on its way (nothing was done; it may work in a moment). A request that never answered (the server went away mid-run) can be retried with the same key after 2 minutes; until then it's 409 `idempotency_in_progress`.
- When a retry runs again, a cash out (`POST …/cash-out`) or a proposal decision (`POST /trades/:id/approve|reject`) that already got as far as its record is answered with that record as it stands (`CashOut`, `TradeDecision`; for a cash out, maybe still `placing` or `unknown`: follow it with `GET /cash-outs/:id`), and nothing is sent again. A refusal kept for such an action is replayed the same way, as its record. A roster move answers with the move under its `moveId`.
- A cash out or roster move can't happen twice even under a fresh key: each carries its own id (`cashOutId`, `moveId`), which the server refuses to send a second time.

### Account (`account`)

| Endpoint | Body | Answer |
| --- | --- | --- |
| `POST /api/v1/sign-out` (needs only `read`) | none | 204; this device's token stops working at once. Never a 429. A retry after a lost answer gets a 401, which means the same: signed out. Its `/live` sockets are closed with code 4401 |
| `POST /api/v1/account/delete` | `{confirm:"delete"}` | 204; the account, everything kept about them and every sign-in of theirs are gone (docs/adr/0024), and nothing is changed at Kalshi, ESPN or Sleeper. Never a 429. A retry's 401 means the first try worked |
| `POST /api/v1/follows` | `{kind:"league"\|"team"\|"player", target, following:boolean}` | every Follow, as in `/viewer` (`follows.response.json`) |
| `POST /api/v1/reactions` | `{itemId, emoji}`: one of 🔥 😱 😭 💀 🐐 👏, or `null` to clear | 204; with `Prefer: return=representation`, 200 and the item's `ItemReactions` after the change (`reaction.response.json`) |
| `POST /api/v1/read-marker` | `{readAt}`: ISO 8601; it only moves forward | 204 |
| `POST /api/v1/league-order` | `{order:[League], hidden:[League]}` | the saved `{order, hidden}`, normalized |
| `POST /api/v1/price-display` | `{priceDisplay}`: `cents` or `multiplier` | the saved `{priceDisplay}` (`price-display.response.json`); every client shows Kalshi prices this way (`/viewer`'s `priceDisplay`) |
| `POST /api/v1/predictions/change-display` | `{changeDisplay}`: `dollars` or `percent` | the saved `{changeDisplay}` (`change-display.response.json`): how Predictions show profit and loss on every client (`/predictions`' `connection.changeDisplay`). 400 until Kalshi is linked |
| `POST /api/v1/fantasy/leagues` | `{leagues?: [{id, enabled?, whoHasEnabled?}], order?: [id]}` (one or both): turn leagues on or off, offer Who Has? from them, and order them. What's left out stays; leagues missing from `order` follow it | every league's `{id, enabled, whoHasEnabled}` in order (`fantasy-leagues.response.json`). 404 if any isn't theirs, and nothing is saved |
| `POST /api/v1/fantasy/big-nights/{id}/dismiss` | none | `{id}`: that card is hidden, and its Player in that league for a week. 404 if it isn't theirs |
| `POST /api/v1/who-has/{id}/answer` | `{teamId}`: the team guessed (an `options` `teamId`), or `null` to pass | `{ownerTeamId, record}` (`who-has-answer.response.json`); it's never offered again, and a second answer keeps the first. 404 if it isn't theirs |
| `POST /api/v1/predictions/sync` | none | 204 once the Viewer's Kalshi positions, settlements and prices have been read; then read `/predictions` again. See [Refreshing](#refreshing) |
| `POST /api/v1/fantasy/sync` | none | 204 once their ESPN and Sleeper leagues have been read; then read `/fantasy` again. See [Refreshing](#refreshing) |

`target` is a League (`nfl`…; college Leagues are followed by Team), a Team id or a Player id.

A Reaction's answer stays 204 by default, so clients built against it keep working; send `Prefer: return=representation` to get the counts back and skip a refetch. A retry must send the same `Prefer` as the first request (a different one is a 422 `idempotency_mismatch`, since the answer's shape differs). 404 if the item isn't on the Timeline.

### Connecting accounts (`account`)

Kalshi, ESPN and Sleeper, from the app (docs/adr/0022). `GET /api/v1/connections` (`read`) says how each stands: null when not connected, else `state`: `ok`; `reconnect`, which only the Viewer can put right, by connecting again; or `trouble`, the service not answering, which is tried again by itself. It also has every Fantasy league found (`enabled` or not) and `kalshiWays`, the ways to connect Kalshi here, best first. ESPN's `profile` is how the last look for leagues went: `read`; `none`, ESPN has no Fantasy profile for that sign-in (often another account than the one they play on); `unread`, ESPN didn't answer; null, or absent from an older server, when that isn't known. Only `read` with no leagues means there are none. Every POST below that finishes answers the same. None ever answers with a key, a cookie or a token.

| Request | Body | What it does |
| --- | --- | --- |
| `POST /connections/kalshi/sign-in` | `{}` | `{ url }`: Kalshi's sign-in page, for the system's sign-in sheet. Good for 15 minutes. 404 when `kalshiWays` doesn't have it. |
| `POST /connections/kalshi/sign-in/finish` | `{ code, state, iss? }` | What the sheet came back to `sportsline://native/kalshi` with. Only the Viewer who began it can finish it, once. 410: Kalshi signed them in but wouldn't show positions; use a key. |
| `POST /connections/kalshi/key` | `{}` | `{ publicKey }` to paste into a new read-only key on Kalshi. The same one for a day. |
| `POST /connections/kalshi/key/finish` | `{ keyId }` | The ID Kalshi gave that key. A wrong one can be sent again; 410 once the day is up. A key that can trade is refused. |
| `POST /connections/espn` | `{ swid, espnS2 }` | The two cookies of an ESPN sign-in, `swid` as the cookie has it. ESPN gives visitors one too, without braces, and it's refused here: someone signed in has `{…}`. If one of their leagues refuses the sign-in, so does this. Signing in again to the same ESPN account (`reconnects`) keeps its leagues and everything with them, and the new sign-in goes in only once ESPN has opened a league with it. With leagues here, another ESPN account is refused and nothing changes: disconnect first. |
| `POST /connections/sleeper` | `{ username }` | Public, so nothing secret is kept. |
| `POST /connections/leagues` | `{ url }` | Adds an ESPN or Sleeper league by its link, or a message with one in it (`league-add.input.json`), when `addsLeagues` is true. 400 in words to show when it isn't a league's link, that account can't see it or has no team in it, or the service didn't answer; then nothing is added. |
| `POST /connections/{kalshi,espn,sleeper}/disconnect` | `{}` | Forgets it and everything read with it. Kalshi's takes the key that can sell too. |

Connecting only adds reading. Cash out needs its own key and this device's `trade` scope; roster moves need their own switch and `roster`: both stay on the web's Agents and Fantasy pages.

A server from before this answers 404: say it's set up on the web.

### Refreshing

Kalshi, ESPN and Sleeper are read in the background anyway (prices every minute, positions every 5, Fantasy every 2, sooner while Games are live). `/predictions/sync` and `/fantasy/sync` are for a Viewer who asks: a pull to refresh, or after a cash out. Don't call them on a timer or when a screen opens. They can take several seconds.

- **4 a minute each for a Viewer**, over all their devices and the web. Past that, 429 `rate_limited` with `Retry-After`: read the stored data again and say nothing.
- 400 when the service isn't linked, no longer accepts the connection, or didn't answer (the message says which, for the Viewer). For the last, and a 429, the same `Idempotency-Key` runs again.
- `/fantasy/sync` is a 204 if either service answered; the other's trouble is on its connection in `/fantasy`.

### Cash out (`trade`)

Selling a Prediction back on Kalshi with the Viewer's trade key (docs/adr/0012): a single into its market's book, a Combo through market makers' quotes. The flow is quote, show, confirm (hold to confirm, as the web does), sell.

1. `POST /api/v1/predictions/{predictionId}/cash-out/quote` `{count?}` (all held if left out) → `CashOutQuote` (`cash-out-quote.response.json`):

   ```json
   { "kind": "single", "cashOutId": "…", "predictionId": "…", "side": "yes", "count": 120,
     "quote": { "quoteId": "…", "price": 0.61, "limitPrice": 0.59, "gross": 73.2, "fees": 2, "net": 71.2, "minProceeds": 70.8 },
     "expiresAt": "…", "error": null }
   ```

   - **Single**: `price` is the best bid for the side held, `limitPrice` the order's worst price (2¢ under). Good for **30 seconds**.
   - **Combo**: `quote` is null: Sportsline has asked Kalshi's market makers. Poll `GET /api/v1/cash-outs/{cashOutId}` (about every second) for `CashOut.quote` (`{id, price, gross, fees, net}`), the best maker quote now; it changes as makers requote. The request lasts **5 minutes**. `error` is set (and nothing was sent) if Kalshi refused the request.
2. `POST /api/v1/predictions/{predictionId}/cash-out` `{cashOutId, quoteId, minProceeds}` → `CashOut` (`cash-out.response.json`):
   - **Single**: `quoteId` from the quote; `minProceeds` is the least, before fees, all `count` contracts may bring: send the quote's `minProceeds`. It sets the order's worst price (`minProceeds / count`, to the cent above). The order is immediate-or-cancel and reduce-only.
   - **Combo**: `quoteId` is the maker quote's `id`; send `minProceeds = count × price` (unrounded). The quote must still be open at no worse a price.
   - 409 `price_moved` if the price is now under `minProceeds / count` (or, for a single, more than 5¢ above the worst price, as the web refuses); 409 `quote_expired` past `expiresAt`. Nothing was sent: quote again and show the new price.
   - The answer's `status`: `filled`, `partial`, `unfilled` (nothing sold at that price), `failed` (Kalshi refused: nothing sold), `accepted` (a Combo still executing: read it again), or `unknown` (sent, the answer lost: Sportsline looks it up within minutes; read it later). Never retry a `failed` or `unknown` one with a new key.
3. `GET /api/v1/cash-outs/{cashOutId}` → `CashOut`, as it stands. `POST /api/v1/cash-outs/{cashOutId}/cancel` closes a Combo's request when the Viewer leaves the sheet → `CashOut` (`expired`).

A Viewer without a trade key gets 400 with "Connect one on the Agents page"; a settled Prediction, 400.

### Agents' trades (`trade`)

Approving what Agents propose (docs/adr/0008).

- `GET /api/v1/trades` → `{key, spentToday, trades}` (`trades.response.json`): pending first. A proposal's `status` past its `expiresAt` reads `expired`.
- `POST /api/v1/trades/{id}/approve` → the `TradeProposal` with its outcome (`filled`, `partial`, `unfilled`, `failed` with `error`, `unknown`). 400 if it's already decided, expired, or its Agent's token was revoked. The Viewer's spending limits apply.
- `POST /api/v1/trades/{id}/reject` → the `TradeProposal`, or `null` if it was no longer waiting (`trade-decision.response.json`).

### Roster moves (`roster`)

ESPN leagues only, for the Viewer's own team, with moves turned on for ESPN in the web app (docs/adr/0010).

- `GET /api/v1/fantasy/{leagueId}/moves` → `{enabled, roster, budget, landsOn, moves}` (`roster-moves.response.json`): whether moves are on, the Viewer's Players (to drop), a budget league's `{left, total, minimum}` (read from ESPN now), when an add or drop made now lands (`landsOn`), and the latest moves. 404 for a Sleeper league or one that isn't theirs.
- `POST /api/v1/fantasy/{leagueId}/moves` `{moveId, kind:"add"|"claim"|"drop", add:{espnId,name}|null, dropId|null, bid|null, landsOn?}` (`add` from [`/players`](#get-apiv1fantasyleagueidplayers), `dropId` an `espnId` from the move options' `roster`) (`bid`: a claim's FAAB bid in a budget league, whole dollars from `budget.minimum` to `budget.left`; 0 when left out; null elsewhere) → `FantasyMove` (`roster-move.response.json`). Make `moveId` (a UUID) when the move sheet opens; a second request with the same `moveId` in the same league returns the move as it stands and sends nothing; in another league it's 422 `idempotency_mismatch`. Sportsline re-reads the league from ESPN first and says (400) if the Player was taken or the drop is no longer on the team. `status`: `done`, `pending` (a claim waiting on waivers), `refused` (ESPN said no; `reason`), `unknown` (no answer: settled at the league's next sync). At most 10 moves an hour.
- `landsOn` is `{period, date, isNow}`: ESPN's scoring period (a day; in football, the week), its day (`null` in football or if unknown), and whether that's the current one. In basketball and baseball, once the day's first Game has started a move lands the next day. It's ESPN's own answer: don't work it out. Send the `period` you showed as the move's `landsOn`; if the move would now land in another, it's 409 `landing_changed` with the new `error.landsOn`, and nothing was sent: show it and confirm again (the same `moveId` is fine, with a new `Idempotency-Key`). Left out, it isn't checked. A kept move has its own `landsOn`; a claim's is `null` (it lands when waivers run, if it wins) and sending one is ignored.

### Lineups (`roster`)

Setting the Viewer's own Lineup in an ESPN league (docs/adr/0010, "Lineups"). Needs the same two switches as roster moves to change it; reading needs only `read`. Any other league is 404.

- `GET /api/v1/fantasy/{leagueId}/lineup?period=` (`read`) → `fantasy-lineup.response.json`: the Lineup in one of ESPN's scoring periods (now's if left out), read from ESPN on every call. `rows` is the screen in order. Each Player has ESPN's `lock`, their `games` (`null` if the schedule couldn't be read) and `moves`: every place they can go, each with its `landsOn`. Only `lock.locked` locks a Player; `lock.at` is to show. `adds` says whether an add made now counts in this period, and until when (`until` is null in football).
- `POST /api/v1/fantasy/{leagueId}/lineup` `{changeId, period, revision, landsOn, moves:[{espnId, toSlotId}]}` → `fantasy-lineup-change.response.json`. `moves` is only who changes slot, made together or not at all. `revision` is the Lineup's; `landsOn` is the `landsOn.period` shown (the later, if they differ). A 200 can be `refused` or `unknown`: read `status`. The same `changeId` is never sent to ESPN twice. 409 `landing_changed`, `player_locked` and `lineup_changed` mean nothing was sent. At most 60 an hour, one at a time in a league.
- `GET /api/v1/fantasy/{leagueId}/lineup/changes/{changeId}` (`roster`) → the change as it stands. For `unknown`, ESPN is asked again.

Every cash out, roster move and trade decision a Mac app makes is kept with that Mac's name and token id, as the web's are kept.

### Catch-up: `GET /api/v1/timeline/changes`

What changed on the Timeline after a cursor, in order, so a client never refetches to fill a gap. Schemas: `timeline-changes.input.json`, `timeline-changes.response.json`.

| Query | |
| --- | --- |
| `since` | **Required.** The highest cursor you have: a page's `cursor`, or the last `/live` event's `seq`. |
| `scope` | As on `/timeline`: keep only what that Timeline covers, as `/live` filters. Without it, every change. Removals always come. (`follows` is answered 400, as on `/timeline`.) |
| `includeRoutine` | As on `/timeline`. |
| `sportsDay` | Only that Sports Day's items and Games. |
| `limit` | Changes looked at per answer (default 500, at most 1000). |

```json
{ "changes": [ { "type": "upsert", "seq": 812, "item": TimelineItem },
               { "type": "game", "seq": 813, "game": GameSummary },
               { "type": "remove", "seq": 815, "id": "gm_…~play:…", "gameId": "gm_…" } ],
  "cursor": 815, "more": false, "reset": false }
```

- Changes are the `/live` events (Plays, Revisions, Overturns with the struck original, Removals, Game updates), each item or Game **once**, at its latest change in the answer, **as it stands now**. Apply them as you apply frames: upsert by `id`, remove by `id`, replace a Game. Items carry no `reactions` (as on `/live`): keep the ones you have, and refetch the page for current counts. Items and Games do carry this Viewer's [`stakes`](#stakes).
- `cursor`: send it as `since` next. It moves past every change looked at, kept by the filter or not. `more: true`: ask again at once.
- `reset: true` (and no changes): the cursor is older than the changes kept (48 hours or more): read `/timeline` and `/games` again.
- Cursors only grow and are never reused, across deploys and restarts. They are global: compare them only with each other.

## Live: `/live`

A WebSocket to the Live Hub (docs/adr/0001, "Fan-out"), carrying what happens after you connect. Send the same `Authorization: Bearer sl_…` header on the upgrade request (a missing or bad one gets a plain 401 before the upgrade).

```
wss://sportsline.dev/live?follows=league:nfl,team:tm_x&routine=1
wss://sportsline.dev/live?game=gm_x
```

- **Query**: `follows` in the Follows form (`league:nfl,team:tm_x`, as a `/timeline` page's `follows` says); `routine=1` to get Routine Plays for League and Game Follows; or `game=<gameId>` for one Game. The web app opens one socket for every League (`follows=league:mlb,league:nba,…&routine=1`) and keeps in each Timeline the upserts its page's `follows` cover.
- **Frames** (server → client): each text frame is a JSON array of events (schema: `live.frame.json`):
  - `{"type":"upsert","item":TimelineItem}`: a new Play or Milestone, or a Revision of one (same `id`; replace it in place). An Overturn arrives as a new `kind:"overturn"` item plus an upsert of the original with `status:"overturned"`.
  - `{"type":"remove","id":…,"gameId":…}`: a Removal; drop it.
  - `{"type":"game","game":GameSummary}`: a Game's new score, status or Situation. Sent where `follows` covers the Game (a League, either Team, the Game), and to every socket whose `follows` has a Player or Fantasy Follow: those name no Game, so they get every scoreboard (their board is the Games their plays came from). `/timeline/changes?scope=` keeps the same ones.
  - Each event also carries `seq`, its catch-up cursor (absent only from a server older than catch-up). Keep the highest you've applied.
- **Keepalive**: send the text `ping` every ~25s; the Hub answers `pong` (without waking up). Ignore `pong` when parsing.
- **Connect and reconnect**: the Hub keeps no history and never replays; the change log does. Load the page (note its `cursor`), connect, then ask [`/timeline/changes?since=`](#catch-up-get-apiv1timelinechanges) the page's cursor: that fills the gap between reading and connecting. On any close, reconnect with jittered exponential backoff (the web app waits between half and all of `min(30s, 1s·2^attempt)`), reconnect at once when the network or app comes back, and after every reconnect ask for the changes since the highest cursor you applied (the last event's `seq`). Only on `reset: true` refetch `/timeline` (first page) and `/games`. Merge by item `id`; applying a change twice is harmless.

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

Then (the token above is `read` only; set `scopes` to `["read","account","trade","roster"]` to try actions):

```sh
AUTH="Authorization: Bearer $TOKEN"
curl -H "$AUTH" localhost:3000/api/v1/viewer
curl -H "$AUTH" localhost:3000/api/v1/viewer
curl -H "$AUTH" localhost:3000/api/v1/timeline/scopes
curl -H "$AUTH" "localhost:3000/api/v1/timeline/changes?since=0&scope=all"
curl -H "$AUTH" "localhost:3000/api/v1/timeline?scope=all&includeRoutine=true"
curl -H "$AUTH" "localhost:3000/api/v1/timeline?scope=league:nfl&includeRoutine=true&before=2026-12-05T22:34:32.900Z"
curl -H "$AUTH" localhost:3000/api/v1/games
curl -H "$AUTH" localhost:3000/api/v1/games/gm_…
curl -H "$AUTH" localhost:3000/api/v1/reactions
curl -H "$AUTH" localhost:3000/api/v1/predictions
curl -H "$AUTH" localhost:3000/api/v1/fantasy
websocat -H "$AUTH" "ws://localhost:3000/live?follows=league:nhl&routine=1"   # type: ping
curl -H "$AUTH" -H "Idempotency-Key: $(uuidgen)" -H 'content-type: application/json' \
  -d '{"kind":"league","target":"nhl","following":true}' localhost:3000/api/v1/follows
```

To run `/native/connect` without Google, start it with stand-in credentials (`--var GOOGLE_CLIENT_ID:x --var GOOGLE_CLIENT_SECRET:x`, which only lets Better Auth build the Google URL). After `GET /native/connect?…` (keep its `sl_native_connect` cookie), stand in for Google: insert a `session` row for a local user with `created_at` now (ms) and a random `token`. Then call `/native/connect/complete` with that cookie and `better-auth.session_token=<token>.<base64 HMAC-SHA256 of token with BETTER_AUTH_SECRET>` (URL-encoded). It answers 302 to your `redirect` with `token` and `state`.

The Scheduler starts on the first request and syncs today's schedules within a minute or so; until then `/games` may be empty.

## Entity screens

What the web's Play sheet, Player and Team pages, Follows search and Alerts screen read, through the same functions as their server functions (`src/lib/games/playDetail.ts`, `src/lib/players/read.ts`, `src/lib/teams/read.ts`, `src/lib/viewer/followables.ts`, `src/lib/push/levels.ts`); tests hold each answer equal to the web's. Routes are in `src/lib/api/entityRoutes.ts`, answer shapes in `src/lib/api/entitySchemas.ts`. Every `GET` here is scope `read`; an unknown id is a 404 `not_found`, a bad query a 400 `bad_request`.

### `GET /api/v1/plays/{playId}`

A Play (any Timeline item id) with its Game and each Involved Player: `{ item: TimelineItem, game: GameSummary, players: [{ player, lines, headshotUrl, team }] }`. `lines` are the Player's in-Game stat lines as of this Play (`"2-3, HR, 2 RBI"`), MLB only, else empty; `team` is their current Team (a `TeamRef`), for the photo's badge. Schemas: `play.input.json`, `play.response.json`.

### `GET /api/v1/players/{playerId}`

The Player screen's first load: `{ player, items, nextBefore, predictions, fantasy, rosters }`. Schemas: `player.input.json`, `player.response.json`.

- `player`: `id`, `name`, `league`, `position`, `headshotUrl`, and `team` (a `TeamRef` with `name`, or null).
- `items`: up to 50 Plays naming them, newest first (`TimelineItem`s); `nextBefore` is the cursor for `/plays` below, null at the end.
- `predictions`: the Viewer's open Predictions with a Leg on this Player (`Prediction`, as `/predictions` has them); empty without a Kalshi link.
- `fantasy`: this week's Matchups with the Player on either side: `{ league: {id, sport, provider, name, teamName}, side: "mine"|"opponent", team, player: LineupPlayer }`. `side: "mine"` is the Viewer's team (`player.starter` says whether they start); `opponent` is the team facing them, named by `team`.
- `rosters`: `{ teams, unread }`. `teams` is every one of the Viewer's leagues where a Fantasy team has the Player, in the Viewer's order: `{ league: {id, sport, provider, name}, team, mine }`, bench, injured reserve and taxi squads included. It includes leagues already in `fantasy`. `unread` names the leagues that couldn't be checked (never read, not read for three days, or two Players share the name): say so rather than "available". From the rosters the last sync kept, so it asks ESPN and Sleeper nothing. Absent from an older server.

### `GET /api/v1/players/{playerId}/plays`

A further page of their Plays: `?before=` the last page's `nextBefore`. `{ player, items, nextBefore }`. Schemas: `player-plays.input.json`, `player-plays.response.json`.

### `GET /api/v1/players/{playerId}/detail`

What the Player screen reads from the Source, apart, as it can be slow: `{ overview, game, line }`. Schemas: `player.input.json`, `player-detail.response.json`.

- `overview` (`PlayerOverview`, null when the Source has none or can't be reached): `season` (`title`, `stats` of `{label, value, group?}`), `recent` Games newest first (`date`, `opponent` abbreviation, `home`, `result`, `score`, `line`, and `value`, the form chart's stat), `form` (`label`, `average`, `averageLabel`: the chart's headline stat and its average line), `next` Game, `news`, the latest fantasy `note`, and a `fantasy` standing (`"WR12 · 98% owned"`).
- `game`: their Team's Game: live now, else the next one within 10 days, else today's Final (a `GameSummary`, or null). `line`: their rows in its box score, each `{title, columns, values}`.

The web asks again every 30 seconds while `game.status` is `live`.

### `GET /api/v1/teams/{teamId}`

The Team page: `{ team, games, roster, scheduleError, predictions }`. Schemas: `team.input.json`, `team.response.json`.

- `team`: `id`, `name`, `abbreviation`, `logoUrl`, `league`, `colors`, college football's `rank` and `conference`, and `record` from the season's Finals (`"10–7"`, `"6–2–1"` in the NHL with overtime losses).
- `games`: the season from the Source, by start time: `sourceGameId`, `gameId` (Sportsline's id when the Game is stored, else null), `sportsDay`, `startsAt`, `status`, `home`, `opponent` (`id` when known, `name`, `abbreviation`, `logoUrl`, `rank`), `score` (`team`, `opponent`) and Finals' `result` (`W`, `L`, `T`, `OTL`).
- `roster`: by position then name, `{id, name, position, headshotUrl}`.
- `scheduleError`: the Source couldn't be reached; `games` is empty, the rest stands.
- `predictions`: the Viewer's open Predictions with a Leg on this Team.

### `GET /api/v1/teams/{teamId}/games/{sourceGameId}?sportsDay=`

Open one of the Team's `games` that has no `gameId` yet, as the web's Team page does before going to it: a Game already stored answers at once; otherwise its League's `sportsDay` (the row's) is read from the Source (at most once a minute), storing the Game and backfilling it if it has been played. Answers `{ gameId }`; then read it with `/games/{gameId}`. 404 when the Source doesn't list it or the day is out of reach (earlier than a past Sports Day can be backfilled, or more than 3 days ahead). Offer it, as the web does, when `gameId` is set or `status` is `final` or `live`. Schemas: `team-game.input.json`, `team-game.response.json`.

### `GET /api/v1/standings/{league}`

A League's Standings: `{ league, season, teams, views }`. Read from ESPN at most every 5 minutes; 400 when it can't be reached and nothing is kept. Schemas: `standings.input.json`, `standings.response.json`.

- `teams`: every one, with its `record`, `streak`, `clinched` (`in`, `out` or null), its place in its `conference` and `division` (`{name, rank}`) and `overallRank`; the NHL's `points`; college's `conferenceRecord` and `apRank`. `teamId` is Sportsline's id when known (open it with `/teams/{teamId}`).
- `views`: the ways to look at them, in order: `conference`, `division`, `overall`; `conference` and `ranking` for college. Each has `tables`, whose `rows` name a team by `key`, with its `rank` there and `gamesBack`; `cuts` say after which row the playoffs cut off, if the season ended today. The NHL's `conference` tables are each division's top three, then the wild card.

### `GET /api/v1/follows/search?q=`

The Follows search box: Teams (up to 8) whose name or abbreviation contains `q`, then Players (up to 15) whose name does, those on a Team first. `q` is 2–60 characters. Each is a `FollowEntry`, as in `/viewer`'s `follows` (for a Player, `detail` is `"PHI · SS"` and `logoUrl` their Team's); follow one with `POST /follows`. Schemas: `follows-search.input.json`, `followables.response.json`.

### `GET /api/v1/follows/teams?leagues=`

The first-run picker's list: every Team in these Leagues (comma-separated, `leagues=nfl,nba`), by name, as `FollowEntry`s. Schemas: `follows-teams.input.json` (the Leagues as an array), `followables.response.json`. Whether the web's first-run picker has been done or dismissed is web-only (`/me`'s `firstRunDone`).

### `GET /api/v1/alerts` and `POST /api/v1/alerts` (`account`)

The Viewer's Alert level for each source, defaults until changed: `{ following: "scores"|"finals"|"off", predictions: "key"|"scores"|"off", fantasy: "key"|"mine"|"off" }`. POST takes all three, saves them and answers them. It is an action like the other `account` ones: a device token holding `account`, an `Idempotency-Key`, the same answers to retries. The levels apply to every device the Viewer gets Alerts on. Schemas: `alerts.input.json`, `alerts.response.json`.

### Alerts on the iPhone: `/api/v1/alerts/phone`

The same Alerts, sent to the iPhone app through Apple (APNs, docs/adr/0016) by the levels above. They're this phone's: the one the device token signed in on.

- `GET /api/v1/alerts/phone?environment=production` (`read`): `{ available, on }`. `available` is false until the server has an APNs key for that environment: don't ask for permission, and show Alerts as unavailable. `on`: this phone's push token is kept. `environment` is `production` for TestFlight and the App Store, `sandbox` for a build run from Xcode, as its `aps-environment` says.
- `POST /api/v1/alerts/phone` (`account`): `{ token, environment, timeZone? }`, the APNs device token in hex (64–200 characters). Answers the same. Send it each time iOS hands the app one, at every launch. One a phone: a new one replaces the last, and one another sign-in held moves to this one. Nothing is kept while `available` is false. `timeZone` (IANA) is for a time an Alert says; without it, Eastern.
- `POST /api/v1/alerts/phone/remove` (`account`), no body: 204, whether or not there was one.

The token also goes when the app signs out, is revoked on the Agents page or is retired as the oldest device, and when Apple says it's no longer valid. Schemas: `phone-alerts.input.json`, `phone-alerts-on.input.json`, `phone-alerts.response.json`.

### The iPhone's Live Activity: `/api/v1/live-activity`

One card on the Lock Screen that the server starts, updates and ends (docs/adr/0017), for this phone only. It needs this phone's Alerts on: send `/alerts/phone` first. Every token is hex, 64–400 characters.

- `GET /api/v1/live-activity?environment=production` (`read`): `{ available, on, cardId, timestamp, state, canShow }`. `available` false: show no switch and register nothing. `cardId` is the one card that should be up, or null: end any other. `timestamp` is its last push's. `canShow` is the ids of their live or delayed Games that `show` would put on a card now, card up or not; `[]` when none.
- `POST /api/v1/live-activity/show` (`account`): `{ environment, gameId? }`, when they tap to have the card back and none is up. Answers as the `GET` does, with a new card for **the app to put up itself**: no push starts it. It has all their live Games, with `gameId` the large one for 3 minutes if it's theirs. Swipes and the limits on starts don't count. Then send its update token as for any card; without that in 3 minutes it's given up on. Asked again within 30 seconds, it's the same card. `cardId` null: nothing live to show. 429 `rate_limited` with `Retry-After` after 10 new cards in an hour.
- `POST /api/v1/live-activity/phone` (`account`): `{ environment, startToken, frequentUpdates, ios }`, the push-to-start token, whether iOS allows frequent updates, and iOS's major version. Answers `{ available, on }`; `on: false` with `available: true` means Alerts are off here, and nothing was kept.
- `POST /api/v1/live-activity/phone/remove` (`account`), no body: 204. The card ends.
- `POST /api/v1/live-activity/cards/{cardId}` (`account`): `{ updateToken }`, a card's update token. 204, or 410 when that card isn't wanted: end it. **Until this arrives the server takes the card not to be there and sends ordinary Alerts.**
- `POST /api/v1/live-activity/cards/{cardId}/remove` (`account`): `{ reason: "dismissed" | "ended" }`. 204, also when it's already gone. When the app's build (from its User-Agent) isn't the one that last sent this card's token, the card counts as lost to an app update, not swiped, and its Games may have one more.

While a card is up and shows a Game, that Game's Alerts light the card instead of arriving as notifications. A push's `content-state` is `LiveCardState` in `live-activity.response.json`: `games` in the order to draw, the first the large one, and never an amount of money. A Prediction there can carry its `legs` (at most 5, in the Combo's order, `moreLegs` for the rest), each with a count `now` against its `target`, the `chance` of the Viewer's side while it's `open`, and `state`: `open`, `hit`, `missed`, `paused` (its market has stopped with no result, and then the Combo's `value` is null) or `void` (settled in between, at a value that counts in the Combo's; sent only to a phone that registered with `revision` 4 or more, others get `paused`). A count is `hit` when it's reached, and `open` again if the Source takes it back before Kalshi settles it. Once a Leg's own Game is final, a Player's count that fell short is `missed` (for a "no", `hit`) if the box score shows they played; Kalshi's result, when it comes, always wins, and this never settles anything. A Matchup can carry `starters`, and a Game the home Team's `winChance` where the Source gives one (the NBA and NFL). All of these are optional: leave out what's missing. The registration goes with the sign-in, as the push token does. Schemas: `live-activity.input.json`, `live-activity-phone.input.json`, `live-activity-card.input.json`, `live-activity-card-remove.input.json`, `live-activity.response.json`, `live-activity-phone.response.json`.

A notification has the web's title and body, the default sound, no badge, and `url`: the path a tap opens, read by name and ignoring the rest. `/?game=…&play=…&day=…` (a Play over its Game; no `play` for a Final), `/?scope=fantasy&matchup=…&play=…`, `/?scope=predictions&prediction=…[&play=…]`, `/predictions` (Sharp picks), `/agents` (a trade to approve, for 10 minutes). Its `thread-id` and collapse ID are the Game or Prediction, so a newer Alert about one replaces the older. It's dropped if the phone can't be reached within 10 minutes.

```sh
curl -H "$AUTH" localhost:3000/api/v1/plays/it_…
curl -H "$AUTH" localhost:3000/api/v1/players/pl_…
curl -H "$AUTH" localhost:3000/api/v1/teams/tm_…
curl -H "$AUTH" "localhost:3000/api/v1/follows/search?q=phil"
curl -H "$AUTH" -H "Idempotency-Key: $(uuidgen)" -H 'content-type: application/json' \
  -d '{"following":"finals","predictions":"key","fantasy":"mine"}' localhost:3000/api/v1/alerts
```
