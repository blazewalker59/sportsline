# Sportsline for iPhone: design note

The iPhone app is the Mac app's Rust code with a phone front end, drawn by Rune. It reads the same
`/api/v1` and `/live` (docs/api-v1.md, ADR 0013). It looks like the web app at phone width, in Signal
(docs/design/signal.md), and behaves like an iPhone app. Live Activities stay out (ADR 0015).

## Where the work happens

On `main`, like the Mac app and the web: a short branch from `main`, pushed as soon as it has a commit, a pull request,
merged when CI is green. `ios-games-tab`, where the app was first built, is merged and only kept for its history. Shared
code (`app`, `ui`, `api`) has one copy that both apps use, and CI's "Native (iPhone)" job compiles and tests the phone's
features on every pull request that touches `native/`.

## One codebase, two front ends

```
native/src/                the `sportsline` library
  api live timeline backend media auth demo cashout prefs net   shared
  app                      shared: `State`, what the Viewer can do, the reducer
  ui                       shared parts (theme, signal, images, charts, field, box score) and the Mac's screens
  keys update notify       the Mac's (the Alert rules in `notify` are shared)
  phone/                   new: the iPhone's shell, navigation and screens
  phone/signin.rs          the system sign-in sheet (the iOS-only calls)
  main.rs                  the Mac app's binary, unchanged
  bin/sportsline-phone.rs  new: the iPhone app's binary (needs the `phone` feature)
native/ios/                new: Info.plist, icon, bundle, run and screenshot scripts
```

- **One package, no crate split.** `State` ties api, live, timeline, predictions and fantasy together, and both
  apps want all of it. Rune's handlers are typed on that one `State`, and the phone reuses view parts that are
  private to the library. Separate crates would move about 38,000 lines and open those parts up, for no gain.
- **The `phone` feature** keeps the phone's code out of the Mac app. With it on, the phone's binary also runs
  headless on the Mac, so most screens can be drawn and tested without a simulator.
- **The Mac app doesn't change shape.** Its binary, bundle script and release workflow stay as they are.
  The phone never calls what can't work on iOS: updates (`codesign`, `ditto`, `ps`), the menu bar, `scutil`.
- **A part is shared when both want it the same.** A phone screen that needs another layout is written in
  `phone/` from the shared parts; the Mac's version isn't given switches for it.
- **Checked:** it runs in the iOS simulator (iPhone 17) against a local server, and its unsigned release archive
  passes `ios/testflight.sh --check`. It hasn't run on a real iPhone yet.
- **Checks on each commit:** the Mac's `cargo fmt`, `clippy` and tests; the phone's headless tests at 375 and
  390 points, in light and dark. Simulator screenshots at each milestone.

## Rune's revision

Both apps use one revision, `d8d0236` (`native/Cargo.toml`). It has what the first pin lacked: the status bar's style, and
local notifications and APNs registration, which wait for the Alerts build. The phone also takes `rune-kit-core`, for
its navigation stack; the Mac app doesn't build it.

## Shell

- **Tabs** are Games, Predictions and Fantasy. Following is a filter on Games, first in its row before the Leagues, not a
  tab: it's the same screen with fewer Games. Games returns to the filter last chosen, and the app opens on it (every Game,
  at first). Someone who follows nobody sees every Game, and is asked to follow Teams in a card over them. Each tab shows
  the Timeline in that Scope with its own hero, and keeps its place. Tapping the current tab goes back to its
  root, then to the top. The tab bar is Signal's dock: a solid aluminium tray, the current key raised.
- **Header:** the mark, the connection light, and the account button. Its menu holds what the web's does:
  Follows, Predictions, Fantasy, Alerts, Settings, Sign Out. So far: Following, Predictions, Fantasy, Settings (with Alerts) and Sign Out.
- **Refresh** (`phone/refresh.rs`): one pull, on any screen, has the server read Kalshi and the Fantasy leagues, then
  reads what it stored, then the Stakes on the Plays and Games shown. The app does the same quietly when it opens or comes
  back, if Kalshi was last read over 30 seconds ago (Fantasy: 60). Nothing runs by itself in between. The server takes 4 a
  minute for each from all of a Viewer's devices; over that, what's stored is read and the phone asks again after the wait.
- **Catch-up** opens a sheet: the Finals since the Viewer looked, then the key Plays. Opening one closes it.
- **Alerts** (`phone/alerts.rs`) come from the server through Apple, so they come with the app closed; the phone never makes
  its own (`notify::ALERTS` stays off). iOS is asked only when the Viewer turns the switch in Settings on. The phone then
  registers at every launch. At launch and on every return to the front it makes the server agree with iOS (`agree`): gone
  there if notifications were turned off in iOS's Settings, back when they're allowed again or the server dropped it. An off
  the server didn't hear is sent again then. Until the app is next opened the server can't know, as Apple doesn't say.
  A server that can't send (404, or no key) shows nothing of Alerts.
  A tap opens what the Alert's `url` names, once the first load is in; an Agent's trade opens on the web.
- **Every tap does something.** `no_tap_leads_nowhere` (`tests/all/phone.rs`) taps each kind of thing on every screen.
- **Navigation** is one stack over the Timeline (Rune's `NavigationStack`, `phone/nav.rs`). A Game, Play, Player
  or Team pushes; the edge swipe follows the finger and goes back; a tap on the dock goes all the way back. Going to the screen just
  underneath goes back to it instead of stacking a second copy. What the screens show is the shared entity history
  (`app/entity.rs`), so `/live` updates them as it does the Mac's pane.
- **Feed and Need** (`phone/outlook.rs`; CONTEXT.md) share Games: Need takes the feed's place, under the same hero and
  tiles, and the last choice is kept. The figures and words are all the server's (`/api/v1/outlook`). It's asked for again
  when `/live` moves a Game the Viewer has a Prediction or a Starter in, 4 seconds apart at most, and only while it shows.
  In the feed, **All | Mine** at the row's other end picks the Plays, and is kept too. Predictions and Fantasy have neither. With nothing linked, neither is there.
- **A Game** keeps its score pinned, then its Plays newest first (the home Team from the right), its box score, or what
  the Viewer still needs of it while it's live. Opened from Need, it starts there. A live
  Game has its own `/live?game=` socket, and its box score is read again every 20 seconds, as the web does.
- **A Player** has their recent games as a chart and a table, their Team's Game with their line in it, the season (NBA
  stats against their position, as the web has them), news, the Viewer's Fantasy teams and Predictions, then their Plays
  by Sports Day. **A Team** has its record, recent form, results chart, schedule and roster. A pull reads either again;
  a failed read keeps what's shown and says so. A Prediction there opens its own screen.
- **Names** in a Play's text open the Player; the rest of the bubble opens the Play. Avatars and the scoreboard's sides
  open the Team, and box-score names open the Player.
- **Fantasy** (read-only): the Scope has a card for each Matchup, which narrows the feed and then opens. Fantasy, from
  the account, lists the leagues and connections. Both open the same screen: **a league is one screen with six tabs**,
  pinned under its name (Matchup, League, Standings, Players, Activity, History). It opens on the Viewer's Matchup, or on
  League when there's none, and then has no Matchup tab. Where six don't fit, the strip scrolls and cuts a name in half
  at its edge; Players shows without scrolling at 375 points. There's no swipe between tabs: the tables, the chips,
  the way back and the Matchups already use it. Each tab keeps its place, search and filters until the screen is closed; tapping the tab
  shown goes to its top. Activity and Players are read
  as soon as the league is, so they open filled; History, seldom opened, is read on its first tap.
  - A swipe on Matchup goes to the league's next one or the one before, the Viewer's own first and then as League lists
    them. They go round: after the last is the first. The page follows the finger, and one still on its way is taken hold
    of where it is; those either side are read ahead. A league with one Matchup has nothing to swipe. Dots over the score say which it is. A finger on a
    stat table scrolls the table, and one from the screen's left edge goes back.
  - The race is one line with its shape until it's tapped, and stays as it was left on this iPhone.
  - Matchup: the score, the race or the categories and days, and both Lineups. Its score stays in one line under the tabs
    once its card has scrolled away. A name opens the Player, a figure its breakdown.
  - League: the other Matchups open in the Matchup tab, with "Your Matchup" over the score, and pinned with it, as the way back.
  - Players: the tabs go up with the list; the search (a key until it's wanted), the filters and the column heads stay.
  - Under each available Player's name is their next Game an add would be in time for: bold on a plate on the day an add
    made now takes effect, by the day the add sheet itself shows (`landsOn`), and quiet when it's later. One already
    on, over or put off isn't next. Time is the phone's, and after noon unless it says AM. The Game is never cut; the Team
    before it goes first. The sheet says it too. It reads the server's `nextGame`, and `upcoming` (the next few, each
    with ESPN's `period`) where there is one: without it, a Team playing tonight can't show tomorrow's Game once today
    is locked.
  - A wide stat table's names close up to a photo and a last name as the figures scroll, by just as much as they move, and
    open out again on the way back.
  - Who Has? comes up over the Timeline as on the web. Connecting is in "Setting up". A
    Lineup reads the Games of its other days itself, so a Player's Game shows whatever Sports Day the
    Timeline is on.
- **Predictions** (build 3, read-only): the Scope has its cards, the portfolio in a sheet, and the day's Sharp picks. A
  card narrows the Timeline; tapped again, it opens. A Prediction shows its odds since it was made with the Scoring Plays that
  moved them, the money, each Leg, and its Games. The account menu opens the rest: what's open, Sharp picks, the Record and
  its ranges, the Kalshi connection, and what has settled. Odds are read again every 30 seconds while one of these shows.
  A tap on the chart's strip moves it, where the web drags, so a finger scrolling the page isn't caught.
- **Follow** is on a Player's and a Team's screen from build 2. The list of Follows waits for build 5.
- **Reactions:** a long press on a Play's bubble, in the Timeline or a Game, or the key beside the words on the Play's
  own screen, as on the web.
- **No connection:** the first load is tried again every 10 seconds and on coming back; screens keep what they have,
  and one that failed is read again when `/live` returns.
- **Touch:** targets are 44 points or more. Lists scroll with the system's momentum, a status-bar tap goes
  to the top, and pulling down reads again. Content passes under the dock and stops clear of the home indicator.
- **Text size** follows the system setting. Score rows and the dock stop growing before they break.
- **Haptics:** a tick when a pull will refresh and when a Reaction lands, a firm one when a hold to cash out completes.
  Nothing on scrolling or on live Plays.
- **Coming back** after time in the background asks `/timeline/changes` for the gap and reconnects `/live`; it
  doesn't start over. That also keeps the app well inside its token's rate limit.

## Words

**No unconfident UI.** The screen tells the story; it never explains itself. No line says where data comes from, how often
it updates, how a feature works, what a chart or a control means, or what the Viewer is looking at. If a screen is unclear
without one, the design is wrong: change the label or the layout, or hide the empty section. A shorter explanation is
still an explanation.

What there may be:

- the data, and short labels for it;
- an error, with what to do about it as a key;
- a plain empty state ("No Plays yet.");
- stale or offline, only while it's true;
- what someone needs before an irreversible or real-money action: the price, the fee, the worst price, what's added and
  what's dropped, and a sale or a move that isn't confirmed.

A switch that's off gets one short action, not a description. Labels for VoiceOver stay, and may say more.

## Sign-in

The Mac app waits on a `127.0.0.1` listener while Safari is in front. On an iPhone that would fail: iOS suspends
an app soon after it leaves the screen, and can take its listener away.

**On the iPhone, Google's page opens in the system's sign-in sheet** (`ASWebAuthenticationSession`), over our app.
The Viewer never leaves Sportsline, sees the real address, and has their saved passwords. How the sheet returns:

| | Address | Used for |
|---|---|---|
| 1. Our own web address | `https://sportsline.dev/native/connect/done` | **The released app.** iOS hands it only to an app that sportsline.dev names |
| 2. The app's scheme | `sportsline://native/callback` | The fallback when iOS can't confirm that link, and local builds |
| 3. Loopback | `http://127.0.0.1:<port>/callback` | Development only, until 1 and 2 exist. Not in the released app |

1 and 2 carry the same one-use code, which is useless without a secret only the app holds. 2, and falling back to it
from 1, work in the simulator; 1 itself needs a signed build on a real iPhone. The device token is kept in the iPhone's Keychain.

**Minimum iOS version: 17.4**, the first with https callbacks (`ASWebAuthenticationSession.Callback`, from Apple's SDK
headers). The app needs nothing newer.

**The Team ID** is `SPORTSLINE_TEAM_ID` in `native/ios/App.xcconfig`, repeated only in `IOS_APP_IDS` (`wrangler.jsonc`),
which the server's association file is made from. What the owner sets up with Apple is in docs/ios-release.md.

## Handover: phone sign-in in the TypeScript API

Status: **built, on `main` (PR 116).** **It needs storage**, but no migration: the codes go in
Better Auth's existing `verification` table.

| File | Change |
|---|---|
| `src/lib/native/connect.ts` | The phone's redirects, the challenge, issuing and redeeming codes, the `done` page |
| `src/server.ts` | Also send `/native/connect/token` and `/native/connect/done` to `serveNativeConnect` |
| `src/lib/native/appleAppSite.ts`, `IOS_APP_IDS` in `wrangler.jsonc` | The association file, made from the setting |
| `src/__tests__/lib/native/connect.test.ts` | The server tests below |
| `docs/api-v1.md`, `docs/adr/0013-…` | The flow, and why the phone's differs |
| `src/components/agents/AgentTokens.tsx`, `src/lib/api/v1.ts` | Wording that says "Mac" to an iPhone |

### The flow

1. **The app** makes a `state` and a `code_verifier` (32 random bytes each, base64url, so 43 characters), keeps both in
   memory only, and opens the sheet at

   ```
   GET /native/connect?redirect=<1 or 2 above>&state=<state>
       &code_challenge=<base64url(SHA-256(code_verifier))>&code_challenge_method=S256[&name=<device name>]
   ```

2. **`start`** checks it (table below), adds an optional `challenge` to `Pending`, seals the cookie, and goes to Google
   as today.
3. **`complete`** makes the same checks as today (cookie, 5 minutes, a session made by this sign-in). Then, when
   `pending.challenge` is set, instead of `createToken` it makes a **code** (32 random bytes, base64url), stores only
   its hash, and answers

   ```
   302 <redirect>?code=<code>&state=<state>
   302 <redirect>?error=access_denied&state=<state>     cancelled or failed
   ```

4. **The app** checks `state`, then redeems the code from its own network stack, not the browser:

   ```
   POST /native/connect/token
   content-type: application/json
   {"code": "…", "code_verifier": "…", "state": "…"}

   200 {"token": "sl_…"}            cache-control: no-store
   400 {"error": {"code": "invalid_code", "message": "This sign-in has expired. Start again."}}
   ```

   `createToken(…, 'device', id)` runs here, never earlier. The phone's token appears only in this response body: never
   in a URL, a redirect, a log or the database (`api_tokens` keeps its hash, as now).

`GET /native/connect/done` normally never reaches the server, because iOS takes the redirect. If it does, answer a
static page, "Return to the Sportsline app", that reads and repeats nothing from the address.

### What is stored

One `verification` row for each code. Better Auth's own rows start `auth-state:`, so the two can't be confused.

| Column | Value |
|---|---|
| `id` | `pending.id`, which becomes the device token's id |
| `identifier` | `native-code:` and the hex SHA-256 of the code (`hashToken` does this) |
| `value` | JSON: `viewerId`, `challenge`, `stateHash` (hex SHA-256 of `state`), `name` |
| `expiresAt` | 60 seconds after issue |

The code, `state` and verifier are never stored or logged in the clear. Better Auth deletes expired rows whenever it
reads this table, which every Google sign-in does, so abandoned codes need no cleanup of ours.

### Rules

- **Accepted requests.** Everything else is today's 400 page, with no redirect. The same check runs again in `unseal`:

  | `redirect` | `code_challenge` | Result |
  |---|---|---|
  | loopback, as today | absent | Today's Mac flow, unchanged |
  | loopback | present | 400: the two flows don't mix |
  | exactly 1 or 2 above | 43 base64url characters, method `S256` | The phone flow |
  | exactly 1 or 2 above | missing, malformed, or method missing or `plain` | 400: no downgrade |

- **Single redemption, atomically.** Redeeming starts with one statement,
  `db.delete(verification).where(eq(verification.identifier, …)).returning().get()`. Only the request that gets the row
  goes on. A read followed by a delete would let two requests both win.
- **Any attempt spends the code.** After the delete, check expiry, `state` and
  `base64url(SHA-256(code_verifier)) === challenge`, comparing in constant time. A failure doesn't put the row back: a
  stolen code can then at worst spoil one sign-in, and the Viewer starts again.
- **One answer for every failure.** Unknown, spent, expired, wrong verifier, wrong `state` and a Viewer since deleted
  get the same 400 body.
- **The pending request completes once.** `complete` shows "already used" if its id is in `verification` or `api_tokens`.
- **The endpoint** takes `POST` with a JSON body of at most 2 KB (else 405, 415 or 413). It ignores cookies, sets none
  and sends no CORS headers. The verifier must be 43 to 128 of `A–Z a–z 0–9 - . _ ~`.
- **Lost answer.** If the reply never arrives, the app doesn't retry; the Viewer signs in again. The unused token
  stays listed on the Agents page and counts toward `MAX_DEVICES` until retired or revoked.

### The link between app and site

`/.well-known/apple-app-site-association`, which Apple reads from sportsline.dev:

```json
{ "webcredentials": { "apps": ["V9VDN6JF7R.dev.sportsline.phone"] } }
```

- The https callback is checked through **`webcredentials`**, not `applinks`. `applinks` is only needed if links to
  Games should open the app one day.
- It must answer 200 with no redirect, as `application/json`.
- Apple's servers fetch and cache it, so it must be live **before** the first build that uses it, and Cloudflare's bot
  rules mustn't block it. What Apple holds: `https://app-site-association.cdn-apple.com/a/v1/sportsline.dev`.
- The app carries the entitlement `webcredentials:sportsline.dev`. Test builds add `?mode=developer` to skip the cache.

**When the app falls back to 2:** iOS reports a missing link with the same error code as a cancelled sheet (1), with a
failure reason attached. The app starts again on 2 only when that reason is there, once, with a new `state` and
verifier. Any other failure of 1 does the same, and after a cancel the next try is by 2, so a phone that reports an
unconfirmed link some other way still signs in. This needs confirming on a real iPhone.

**The fragment.** Google's redirect to us ends in `#`, and WebKit carries a fragment over every redirect after it, so the
address the app gets ends in `#` too. The app drops the fragment before reading anything. (testflight-1 didn't, and refused
every real sign-in; the server's `&end=1` is there for it.) A refused return logs which check failed, never a value.

### Beside the Mac's flow

- Same `/native/connect`, cookie, Google step, device-token kind, default scopes (`read`, `account`) and cap of 10,
  which Macs and phones share. `retireOldDevices` runs at redemption for a phone, at completion for a Mac.
- The Mac's requests and answers don't change, except the wording. Installed Mac apps keep working.
- A cookie sealed before the deploy has no `challenge`, so it must still read as a Mac request.
- Wording becomes device-neutral: "Sportsline for Mac", "only opens from the Mac app", "Mac apps" on the Agents page,
  and "for this Mac" in the `missing_scope` messages. The Mac's default name stays "Mac"; the phone sends "iPhone".
- The Mac app could move to this flow later: macOS has the same callback from 14.4.

**Watch for:** `serveNativeConnect` refuses everything but `GET` before it looks at the path, and `REDIRECT` is checked
both in `start` and in `unseal`.

### What this does and doesn't protect

It covers a code that leaks from the address, a log or another app claiming the scheme, and replays of one. With 1,
no other app can receive our code at all.

It doesn't stop a hostile app from running its own sign-in from the start under our name, if the Viewer completes
Google in it. Universal links alone don't close that while the server also accepts 2 and the Mac's loopback. Once 1 is
proven in release, refusing 2 in production narrows it.

### Tests

Server (`connect.test.ts`: the real migrations on Bun's SQLite, a fake clock, no network):

1. The whole flow, for 1 and for 2, gives a token that reads `/api/v1/viewer` as the right Viewer, with `read` and
   `account`, kind `device`.
2. No `Location` header, log line or database row in the flow contains the token or the verifier, and none but the
   one redirect contains the code.
3. Every row of the accepted-requests table; also near misses of each redirect: another host, a subdomain, `http`, a
   trailing `/`, a query, a fragment, a port, user info, capitals, `sportsline:native/callback`.
4. Redeeming twice: the second is refused and the first token still works.
5. Twenty simultaneous redemptions of one code: exactly one 200, and one `api_tokens` row.
6. Good at 59 seconds, refused at 61.
7. A wrong verifier is refused, and the right one afterwards is refused too. The same for a wrong `state`.
8. Unknown, spent, expired, wrong-verifier and wrong-`state` answers are byte-identical.
9. A code from one sign-in with another's verifier and `state` is refused.
10. A second `/complete` for one request issues no second code, both before and after redemption.
11. An `auth-state:` value used as a code is refused, and leaves that row alone.
12. Cancelling at Google returns `error=access_denied` with `state`, and stores no code.
13. A Viewer deleted between completion and redemption gets the same 400 and no token.
14. An eleventh device retires the least recently used at redemption, whichever kind it is; an unredeemed code retires none.
15. Wrong method, content type or size; cookies sent with the `POST` change nothing and none are set.
16. `/done` repeats nothing from its address, whatever is in it.
17. Every existing Mac test passes unedited, except for wording; a cookie sealed without `challenge` completes as a Mac's.
18. The association file parses and names the app; `_headers` gives its type. After the deploy: 200, no redirect.

App:

19. A callback with the wrong or no `state`, or no code, is refused without any request being sent.
20. A new `state` and verifier for each attempt; both are dropped on success, cancel or failure, and never logged.
21. Closing the sheet cancels and never falls back; leaving for another app and returning still signs in; a lost reply
    says to start again.
22. The release build has no loopback listener on iOS.
23. On a real iPhone: 1 works from a clean install, and with the link broken it falls back to 2.

## What the phone needs that the API doesn't offer

One API for web, Mac and iPhone. From comparing the web's server functions with `/api/v1` (2026-12-24). Everything
not listed here is already there.

**Before release**

| Need | Today | Proposed |
|---|---|---|
| Phone sign-in | Loopback only | The handover above |
| Sign out that ends the token | The app only forgets it; the token works until revoked on the web | `POST /api/v1/sign-out`: revokes the calling device token. The Mac should use it too |
| Past Sports Days | The web calls `ensureSportsDay` to fetch a day no one has opened; the API returns it empty | `POST /api/v1/sports-days/{day}/ensure` → `{games, loading}` |
| What this device may do | Only learned from a 403 | `device: {name, scopes}` on `/viewer`, so cash out and roster moves show as off before they're tried |

**For the same features as the web**

| Need | The web's function | Proposed |
|---|---|---|
| Refresh Predictions or Fantasy now (pull to refresh) | `syncKalshiNow`, `syncFantasyNow` | `POST /predictions/sync`, `POST /fantasy/sync` |
| Each Lineup Player's real Game | `getMatchupGames` | `GET /fantasy/{leagueId}/games`, with the server working out the teams |
| Exact "Open in Kalshi" links | `getKalshiLinks` | `links` on `/predictions/{id}`. The Mac app builds its own today |
| Change in dollars or percent | `setChangeDisplay` | `POST /predictions/change-display` |
| Show, hide and order Fantasy leagues; Who Has? on or off | `setFantasyLeagueEnabled`, `reorderFantasyLeagues`, `setFantasyLeagueWhoHas` | `POST /fantasy/leagues` |
| Alerts on the phone | Web push only | Push notifications, below |

**Staying on the web unless the owner says otherwise:** linking Kalshi, ESPN and Sleeper, Agents' tokens, the trade key
and its limits. The app says so and opens the web page.

**Rate limit:** 60 requests a minute for each token. The phone stays inside it, but opening the app and moving quickly
through several screens comes close. Worth raising for device tokens, or counting only actions.

**Before the App Store, not now:** deleting the account (`POST /api/v1/account/delete`; the web has no way either) and Sign
in with Apple. See "Before the App Store".

## Push notifications: what the API would need (not being built)

- `POST` and `DELETE /api/v1/devices/push`: the APNs token and environment, kept with the device token, and removed
  when that is revoked.
- An APNs sender beside today's web push, using the same Alert rules and levels; APNs signing keys as Worker secrets.
- Payloads carrying the Game and Play ids, so a tap opens them, and a collapse id per Game.
- From the owner: Push Notifications on the App ID, and an APNs key.

## The live card

One Live Activity on the Lock Screen and in the Dynamic Island, whatever number of games is on. It starts by itself, with the app closed, when a game goes live that the Viewer follows, has a starter in or has a Prediction on. While it shows a game, that game's big moments light the card up instead of sending an Alert; never both.

**Who does what.** The server starts, updates and ends the card, and chooses and orders what's on it. `native/ios/Card` (SwiftUI, an extension: iOS lets nothing else draw one) draws what it's sent. `native/ios/Bridge` (Swift, linked into the Rust app by `build-rust.sh`: ActivityKit has no other language) hands over the tokens, reports a card that's gone and ends any that isn't the server's. `src/phone/card.rs` says whether the Viewer wants it and opens what a tap was on.

- **iOS may run the app with no window and the phone locked**, only to hand over a token. So the bridge starts before the window does and needs nothing of the app's state. The sign-in moves to `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` once there's a card to register: readable from the first unlock after a restart, on this phone alone.
- **An update iOS can't decode is dropped without a word.** `CardState.swift` reads each field by itself, so an unknown or broken one costs only itself. `SportslineCard` is the name the server starts it by: never rename it.
- **160 points is all the height there is.** `CardLayout.swift` decides what fits: a big moment and the Viewer's own Matchup, which always keeps the last row, then a Prediction's Legs, two across, then one row of other games and how many more, then the win chance, their Starters, and a score in words while it's news. Any other play isn't shown. A name is never cut short for space: a game that doesn't fit joins the count, and Starters give up their last counts first. In StandBy and on the always-on screen the card is black, with nothing dimmed: iOS does that. With none up and something live to put on one, that game's screen and Settings have "Show on Lock Screen": the server makes the card and the open app puts it up, so a swipe or a lost card is one tap to undo. The teams' colors are behind it, darkened until quiet lettering reads (`teamColors` in `CardWidget.swift`). Legs keep the Prediction's own order; short of room, missed ones stay first, then open, paused, hit. `ios/test-card.sh` checks it with the samples the server tests too (`tests/fixtures/live-activity`).
- **Orange is for the live dot and the score that just changed.** Out of date, there's neither, nor a clock: the card dims and shows when it was last right. iOS makes no card out of date sooner than two minutes.
- **No amounts of money:** anyone can read a Lock Screen.
- **Logos** are fetched when building (`ios/logos.sh`), not kept in this repo. A Team without one gets its letters on its color.
- **One switch**, under Alerts, on for everyone with Alerts on. A server without cards shows none.

To see one in the simulator: `SPORTSLINE_CARD=<a sample's path>` in the app's environment (development builds only).

## Roster moves

Add, Claim and Drop in an ESPN league, as the web has them ([ADR 0010](../adr/0010-viewers-make-espn-roster-moves.md)).
Approved for TestFlight from testflight-4. Whether a phone may make them is the server's to say: "Can make roster moves" is
off for every sign-in until its owner turns it on, on the Agents page. A development build sends moves only to a server
on this Mac.

- **Where:** a key beside each Player in a league's PLAYERS (a green plus to add, a clock for a claim, which waits), DROP
  beside the filters, and ADD, CLAIM or DROP beside each ESPN league on a Player's own page. Moves still waiting stand
  over the table; what's over is one line under it, a tap away.
- **The words are add and drop.** A green + is beside who's added and a red − beside who's dropped: on the sheet, in the
  outcome, in Your moves and in Activity. A move that does both is an Add/Drop.
- **The sheet** names the league, who's added, who's dropped, and the bid with what's left of the budget. One line by Confirm says when: "Takes effect today",
  "Takes effect Saturday, December 26", or for a claim, when waivers run. One Confirm.
- **The day is the server's** (`landsOn`), never worked out here; a server that gives none gets no line. The day shown is
  sent with the move. If it would now land on another, nothing is sent: the sheet comes back with the new day, and only
  another Confirm sends it.
- **Sent once.** The move's id and key are made with the sheet. Confirm writes it to `roster-moves.json` first; if it
  can't be written it isn't sent. A retry sends the same id and key, never more than a minute after Confirm.
- **No answer:** its league takes no other move, here or after a restart, until the server's record of it says how it came
  out. No record counts as never sent only after two minutes and a new read of ESPN's rosters. A move made elsewhere that
  ESPN hasn't answered locks the league here too. Signing out keeps the lock. Nothing unlocks it by hand.
- **Off:** without "Can make roster moves" for this iPhone, or with moves off for ESPN, the keys aren't there: one line
  says so and opens the page that turns it on.

## ROSTER

A league's tab for setting your own Lineup, behind the `lineup` feature, which `ios/build-rust.sh` turns on for every iPhone
build. A development build changes a Lineup only on a server on this Mac.

- **What's there:** starters in the server's slot order with the empty places among them, then Bench and IR. Over
  them, for the day shown, how many on the roster have a Game (bench too, not IR) and how many starting places have
  someone who plays. Games that couldn't be read (`games: null`) say nothing, and then neither count is there.
- **Quiet marks, no filled rows:** a starter without a Game says so in a muted red; Out, Suspended and Empty keep the
  full one. By the day, a benched Player's Game is green while they could still start in it: not once it's on, over or
  locked, nor if they're out. Only the court lights a row.
- **When it takes effect:** the server's date; "Week 17" only in football. ESPN's schedule can be down, and then a day has no date:
  "today" if it's now's, "tomorrow" only if it's the next period, else "later". The add/drop sheet says the same
  (`LandsOn::effect`), in the app's own words even when the server sends some. The strip is then Today and Tomorrow.
- **The day** is a strip of keys, today first, with its full date as the heading. Football has its week and no strip.
- **To move someone,** tap them: only the places the server gives them stay lit. Tap one and it's sent, with no
  Confirm. A tap on an empty place first works the same way round, or opens PLAYERS for that slot.
- **A change that lands on a later day** goes to that day, puts them there and waits: "Takes effect Saturday, December
  26" and Move. If the server says the day has changed, the new one is shown and only Move sends it.
- **Locked** is a padlock and a dimmed slot, from the server's word on ESPN's status and never from the clock.
- **Sent once,** as roster moves are: the change is written to `lineup-changes.json` before it's sent, a retry has the
  same id and key and is never more than a minute after the tap, and its league takes no other change until the
  server's record says how it came out. No record counts as never sent only after two minutes.
- **Refused:** they go back to where they were, with ESPN's reason on the row.
- **Quick lineup** (`lineup/best.rs`, `quick.rs`) sets the day shown, or every day left in the matchup:
  - **Who starts:** the most starting places with someone who plays. Between two who could, one who isn't doubtful, then
    the most points, projected or else averaged. A category league has no points: whoever starts and plays stays, and the
    most rostered come in. Then the fewest moves.
  - **Never:** adds, drops, IR, anyone locked or whose Game has begun.
  - **Every move is shown by the day,** and nothing is sent until Set lineup. "Already set" when there's nothing to do.
  - **A day at a time,** in order, each an ordinary change with its own record. ESPN can copy a day's Lineup to the days
    after it, so each is read again first and brought to the Lineup that was shown for it, whatever it is by then. A
    day whose roster, injuries or Games changed since is left alone. One that's refused doesn't stop the next, and the
    sheet says which. Stop, five minutes, or the day turning over ends it.
  - **Head-to-head leagues only.** A season-long one limits the Games each place can use, which the server doesn't give.
- **Lineup guard** (`lineup/guard.rs`): a Starter is out with a Game still to come.
  - **On the Fantasy tab,** under the Matchups: who, and when it locks. It comes from the server with the leagues, so it's
    there whether or not the Alert came, and not while the phone is offline.
  - **The Alert or its key** opens the league's ROSTER, reads it again, then opens Quick lineup over it. Another day's, moves
    turned off, or Sleeper: only the roster. Already put right: "Already set".
  - **The sheet** says when it locks, who takes whose place, and who has no one: "Find an SG" goes to PLAYERS. It's worked out
    from the roster just read, never from the Alert, and read again when the app is back in front or the lock passes.
- **Look only:** Sleeper, a server without the routes, and a phone without "Can make roster moves".
- Rune posts no announcements on iOS, so `phone/voice.rs` does: moved, not moved, locked, the day changed.

## Builds

TestFlight first, in small builds. The App Store comes later (docs/ios-release.md).

| Build | What's in it |
|---|---|
| 1 | Sign-in, the live Timeline, and Game and Play detail opened from a tap. Solid enough to use daily |
| 2 | Player and Team, with Follow, and names that open them |
| 3 | Predictions, read-only. Cash out came with testflight-6 (docs/design/iphone-cash-out.md) |
| 4 | Fantasy, then ESPN roster moves; ROSTER came with testflight-6 |
| 5 | Following and Settings, then Alerts |

- **Screenshots of sign-in and the Timeline go to the owner before any other screen is built.**
- **What isn't finished isn't shown.** No tab, menu row or tap leads to a stub. In build 1 the dock has Following and
  All; Predictions and Fantasy join with their builds.
- **Money and rosters:** no screen reaches cash outs or ESPN roster moves until their slice is done, with the web's
  safeguards: hold to confirm, one id for each action, and the server's scopes and limits. (The calls that
  sell or approve a trade are left out when building for iOS, and `ios/check-app.sh` looks. A phone's token also can't do either until switched on for it on the web.)
- **Build 1 needs from the API** the sign-in above, live on sportsline.dev. Sign out that ends the token, and past
  Sports Days, should come with it.

### Before the App Store

Not needed for TestFlight with internal testers, and not being built now:

- **Sign in with Apple**, or another private option beside Google.
- **Deleting the account** from inside the app.
- App privacy answers, a privacy policy address, an age rating, screenshots, a review account.
- App Review's view of showing Kalshi positions and selling them.

## Revisions

A Source revises most football Plays within a minute: a tackler added, a clock fixed. No feed or list
says so in words. A Revision that counts gets an editor's **change bar**: 3 × 16 points, corners 1.5,
`--muted`, 4 points past the bubble's far edge (the side away from the avatar) and centered on its
height. It sits on the page, never on a Team's tint; it's out of the layout; it's a bar, so it isn't
taken for unread (orange) or a Reaction (a pill underneath). VoiceOver adds "Revised"; Play detail names
what changed in a badge ("Revised yards").

What counts is the points, the result, the yards, or who made the Play: the API's `revisedFacts`, any of
them, on a Play that still stands. The web and the Mac mark by the same rule.

## Standings

A League's Standings are two taps from Games: its chip, then Standings in the panel over the row. A Team's page says where
it stands ("7th in West · 2nd in Northwest · 11th overall"), which opens them on its conference with it marked. By
conference (with a line where the playoffs would cut off today), by division, or overall; the NHL's conference view is each
division's top three and then the wild card. A college League shows one conference at a time, a followed Team's first, and
the Top 25. A check is a clinched place; a Team that's out is muted; one that's followed is bold. Every Team opens.
They're read again when they're over 5 minutes old, as the server keeps them.

## Names in a Team's color

A Player's name keeps its Team's ink unless that is under 4.5:1 on what it's drawn on (the bubble's own
tint, either Team's). Then it's mixed toward white (dark) or black (light) by as little as reaches it,
which keeps the hue. A tackler's quieter name is held to the same.

## A combo's bar

- **One part for each Leg, in the color of the Team it's on** (`leg_inks` in `phone/kalshi.rs`), as full as its Odds. A
  Player's Leg takes their Team's color; a pick against a Team takes the other one's. An over or under on a game is on
  nobody, and stays white. The tick on the Leg's row, its bar and its part of the Need tab are the same color.
- **Two Teams that look alike**: the first takes its second color, if that sets it apart from every other Leg. It's never
  the orange that means live. Where neither helps, the names do the work.
- **One order**: title, bar and rows go by when the Games start (`legs::in_order`). A combo with a name of its own keeps it.
- **Names under the parts** are whole or not there: a Player's last name, else the Team's letters, and if any one of them
  doesn't fit, none are shown.
- **Settled is a full part with a mark on it**, a tick, a cross or a dash, so a green or red Team is never read as won or
  lost.
- **A Leg that's won is only its green bar** in the list, with no score or line of its Game, however it's found or when it
  wins. A tap opens it to all of it and another shuts it; each opens by itself and stays so when the combo is read again
  (`legs::is_open`). A Game with another Leg on it, still to play or lost, keeps its score, once.
- **A Team to win doesn't fill its row.** A row fills toward a count, like 21 of 25 points. Odds aren't a count, and the
  bar at the top already draws them.

## Headers and tabs

- **Nothing is drawn on a header's edge**: no Team or side colors, no rule. The colors are on what they belong to, a
  name, a line or a bar, where they say something.
- **A tab control has room on both sides**: 16 points or more between it and the Back key or whatever is over it, and as
  much to what's under it. That holds scrolled too: what goes under the header fades out before it, never against it.
- **Space groups.** What belongs together (names, scores and how they split) is 4 points apart; one group from the next, 20.
- **Each thing is said once.** On a Matchup the header has the league, its source and the week; the score has the names,
  records and figures. One bar says how it splits, and a points Matchup with a line has no bar: the line says it. The
  categories have no legend and don't repeat the score. An abbreviation is the league's own, used only where a name won't fit.
- A record is beside its name if both sides have the room, else under it on both; on a card, always under it, so every league's is as tall. On a narrow screen the header drops the
  source before the week.

`tabs_have_room` (`tests/all/phone_fantasy.rs`) holds the distances at every phone and text size.

## Setting up

Games, Predictions and Fantasy are always on the dock, for everyone. One with nothing in it yet shows what it would be:

- **An example of the tab**, the demo's own card drawn as the Viewer's would be, marked EXAMPLE. Then a line, one main key
  (Connect Kalshi; Connect ESPN, with Sleeper second), and what Sportsline can and can't do with it. On a small phone the
  key comes before the example, so it's never under the dock (`an_empty_tab_has_its_key_in_reach`).
- **The key goes straight to their sign-in.** Kalshi's is in the system's sheet; closed or refused, "Use a key instead" is
  offered: our server makes the pair, the Viewer pastes the public half into Kalshi and brings back the Key ID. No private
  key is ever on the phone. ESPN's is its own page in a web view that keeps nothing (`ios/Bridge/EspnSignIn.swift`): the two
  cookies ESPN sets go to the server once. Sleeper takes a username.
- **The same screen** says it worked and what came over, switches leagues on and off, signs in again when a service has
  ended it, and disconnects, which is asked twice. It opens from its tab, Settings, and the Predictions and Fantasy screens.
- **What went wrong is said in words, with a key that goes on.** A service's own error text is never shown: how it stands
  comes from `/connections` (docs/adr/0022).
- **Cash out and roster moves aren't part of it.** They stay off until switched on, on the web.
- A server from before `/connections` answers 404: the example still shows, with the web's address for its key.

`src/phone/accounts/scenes.rs` has every state with made-up accounts: `SPORTSLINE_OPEN=setup:fantasy`, `account:espn/none`.

The web's own navigation still hides the tabs until they're set up; showing them always goes with its redesign.

## The orange dot

It means live, or a score. A selected tab, chip or segment has its raised or filled cap and nothing
else; a Stake, a starter, reading again and Catch-up have no orange dot either.

A Player on the court right now has their whole row lit in it, faintly, with a solid edge: in a box
score, a points Lineup and the Roster, Starter or bench. A live Game alone doesn't light a row.
