# Sportsline for iPhone: design note

The iPhone app is the Mac app's Rust code with a phone front end, drawn by Rune. It reads the same
`/api/v1` and `/live` (docs/api-v1.md, ADR 0013). It looks like the web app at phone width, in Signal
(docs/design/signal.md), and behaves like an iPhone app. Live Activities stay out (ADR 0015).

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
- **Checked:** the library compiles for `aarch64-apple-ios-sim` with no edits (2026-12-24, Rune `804d4a0`).
  It hasn't run there yet.
- **Checks on each commit:** the Mac's `cargo fmt`, `clippy` and tests; the phone's headless tests at 375 and
  390 points, in light and dark. Simulator screenshots at each milestone.

## Rune's revision

The phone starts on the Mac app's pin, `804d4a0`. From its source, that has the soft keyboard, clipboard, haptics,
momentum, safe areas, text size and the edge swipe. Three things exist only in Rune's dev branch:

| Missing at the pin | Until the pin moves |
|---|---|
| Local notifications, APNs registration | Alerts can be read and set, but the phone delivers none |
| Status bar style | The app follows the phone's light or dark; no appearance setting of its own |
| Context menus, photo picker | Not needed so far (Reactions use a sheet) |

Moving the pin also moves the Mac app, so it waits for the Mac app to be checked against dev
(`~/hopper/research/blood-ios/RUNE-IOS.md`).

## Shell

- **Tabs** are the web's four Scopes, in the server's order: Following, All, Predictions, Fantasy. Each shows
  the Timeline in that Scope with its own hero, and keeps its place. Tapping the current tab goes back to its
  root, then to the top. The tab bar is Signal's dock: a solid aluminium tray, the current key raised.
- **Header:** the mark, the connection light, and the account button. Its menu holds what the web's does:
  Follows, Predictions, Fantasy, Alerts, Settings, Sign Out.
- **Navigation** is a stack per tab. A Game, Play, Player, Team, Prediction or Matchup pushes; the edge swipe
  follows the finger and goes back. Short choices (the Sports Day, a Reaction, cash out) are bottom sheets.
- **Touch:** targets are 44 points or more. Lists scroll with the system's momentum, a status-bar tap goes
  to the top, and pulling down reads again. Content passes under the dock and stops clear of the home indicator.
- **Text size** follows the system setting. Score rows and the dock stop growing before they break.
- **Haptics:** a tick when a pull will refresh and when a Reaction lands, a firm one when a hold to cash out completes.
  Nothing on scrolling or on live Plays.
- **Coming back** after time in the background asks `/timeline/changes` for the gap and reconnects `/live`; it
  doesn't start over. That also keeps the app well inside its token's rate limit.

## Sign-in

The Mac app waits on a `127.0.0.1` listener while Safari is in front. On an iPhone that would fail: iOS suspends
an app soon after it leaves the screen, and can take its listener away.

**On the iPhone, Google's page opens in the system's sign-in sheet** (`ASWebAuthenticationSession`), over our app.
The Viewer never leaves Sportsline, sees the real address, and has their saved passwords. The sheet can return in two ways:

| | A. Loopback, today's API | B. The app's address and a one-use code |
|---|---|---|
| How it returns | `http://127.0.0.1:<port>/callback`, as on the Mac; our app is in front, so its listener runs | `sportsline://native/callback`, which iOS hands to the sheet |
| Viewer switches to a passcode app | iOS may suspend us, and the listener can miss the answer; they start again | Works: nothing is listening |
| What the address carries | The token itself | A code that is useless without a secret only the app holds |

**A is for development only. The released app uses B, and has no fallback to A.** B goes into the Blood backend
only, made by the integrator once the cutover is verified; the JS server never gets it. If the cutover were rolled
back, phones already signed in would keep working and new phone sign-ins would get the 400 page until Blood
returned. Neither route has been run on iOS yet. The token is kept in the iPhone's Keychain either way.

## Handover: phone sign-in in the Blood backend

Status: **proposed, ready to build after the cutover is verified.** It touches `slserver/native.blood`, one route in
`slserver/serve.blood`, and `docs/api-v1.md`. **It needs storage** (an earlier draft said it didn't): a code that is
stored hashed and works once can't live only in a signed cookie. The existing `verification` table is enough, so
there is **no migration**.

### The flow

1. **The app** makes a `state` and a `code_verifier` (32 random bytes each, base64url, so 43 characters), keeps both in
   memory only, and opens the sheet at

   ```
   GET /native/connect?redirect=sportsline://native/callback&state=<state>
       &code_challenge=<base64url(SHA-256(code_verifier))>&code_challenge_method=S256[&name=<device name>]
   ```

2. **`connect_start`** checks it (table below), adds `challenge` to the sealed cookie, and goes to Google as today.
3. **`connect_complete`** makes the same checks as today (cookie, 5 minutes, a session made by this sign-in). Then, in
   place of a token, it makes a **code** (32 random bytes, base64url), stores only its hash, and answers

   ```
   302 sportsline://native/callback?code=<code>&state=<state>
   302 sportsline://native/callback?error=access_denied&state=<state>     cancelled or failed
   ```

4. **The app** checks `state`, then redeems the code from its own network stack, not the browser:

   ```
   POST /native/connect/token
   content-type: application/json
   {"code": "…", "code_verifier": "…", "state": "…"}

   200 {"token": "sl_…"}            cache-control: no-store
   400 {"error": {"code": "invalid_code", "message": "This sign-in has expired. Start again."}}
   ```

   The device token is minted here, never earlier, and appears only in this response body: never in a URL, a
   redirect, a log or the database (`api_tokens` keeps its hash, as now).

### What is stored

One `verification` row for each code, beside the `auth-state:` rows already there:

| Column | Value |
|---|---|
| `id` | the pending request's id, which becomes the device token's id |
| `identifier` | `native-code:` and the hex SHA-256 of the code |
| `value` | JSON: `viewerId`, `challenge`, `stateHash` (hex SHA-256 of `state`), `name` |
| `expires_at` | 60 seconds after issue |

The code, `state` and verifier are never stored or logged in the clear. Issuing a code also deletes
`native-code:` rows that have expired, so abandoned sign-ins don't pile up.

### Rules

- **Accepted requests.** Everything else is today's 400 page, with no redirect:

  | `redirect` | `code_challenge` | Result |
  |---|---|---|
  | loopback, as today | absent | Today's Mac flow, unchanged |
  | loopback | present | 400: the two flows don't mix |
  | exactly `sportsline://native/callback` | 43 base64url characters, method `S256` | The phone flow |
  | exactly `sportsline://native/callback` | missing, malformed, or method missing or `plain` | 400: no downgrade |

- **Single redemption, atomically.** Redeeming starts with one statement,
  `DELETE FROM verification WHERE identifier = ? RETURNING id, value, expires_at`. Only the request that gets the row
  goes on. A read followed by a delete would let two requests both win.
- **Any attempt spends the code.** After the delete, check expiry, `state` and
  `base64url(SHA-256(code_verifier)) == challenge`, comparing in constant time. A failure doesn't put the row back: a
  stolen code can then at worst spoil one sign-in, and the Viewer starts again.
- **One answer for every failure.** Unknown, spent, expired, wrong verifier and wrong `state` get the same 400 body.
- **The pending request completes once.** `connect_complete` shows "already used" if its id is in `verification` or
  `api_tokens`.
- **The endpoint** takes `POST` with a JSON body of at most 2 KB (else 405, 415 or 413). It ignores cookies, sets none
  and sends no CORS headers. The verifier must be 43 to 128 of `A–Z a–z 0–9 - . _ ~`.
- **Lost answer.** If the reply never arrives, the app doesn't retry; the Viewer signs in again. The unused token
  stays listed on the Agents page and counts toward the 10-device cap until retired or revoked.

### Beside the Mac's flow

- Same `/native/connect`, cookie, Google step, device-token kind, default scopes (`read`, `account`) and cap of 10,
  which Macs and phones share. `retire_old_devices` runs at redemption for a phone, at completion for a Mac.
- Mac requests and answers stay byte for byte as they are, except the wording below. `parity/api/flow-native.jsonl`
  keeps guarding that. The phone's cases go in Blood's own tests, since the JS server has nothing to compare.
- A cookie sealed before the deploy has no `challenge`, so it must still read as a Mac request.
- Wording becomes device-neutral: "Sportsline for Mac", "only opens from the Mac app", and "Mac apps" on the Agents
  page. The Mac's default name stays "Mac"; the phone's is "iPhone".

**Watch for:** `url_with_params` adds a `/` to an address with no path, which is why the redirect has one.
`serve_native_connect` refuses everything but `GET`, so `serve.blood` needs a separate route for the new `POST`.

### What this does and doesn't protect

It covers a code that leaks from the address, a log or another app claiming the scheme, and replays of one. It
doesn't stop a hostile app from running its own sign-in from the start under our name, if the Viewer completes
Google in it; the Mac's flow has the same limit. Universal links would close that, and need a paid Apple account.

### Tests

Server (a fake clock, no network):

1. The whole flow gives a token that reads `/api/v1/viewer` as the right Viewer, with `read` and `account`, kind `device`.
2. No `Location` header, log line or database row in the flow contains the token, the code or the verifier in the clear.
3. Every row of the accepted-requests table; also near misses of the redirect: another host, a trailing `/`, a query, a
   fragment, a port, user info, capitals, `sportsline:native/callback`.
4. Redeeming twice: the second is refused and the first token still works.
5. Twenty simultaneous redemptions of one code: exactly one 200, and one `api_tokens` row.
6. Good at 59 seconds, refused at 61.
7. A wrong verifier is refused, and the right one afterwards is refused too. The same for a wrong `state`.
8. Unknown, spent, expired, wrong-verifier and wrong-`state` answers are byte-identical.
9. A code from one sign-in with another's verifier and `state` is refused.
10. A second `/complete` for one request issues no second code, both before and after redemption.
11. A `native-code:` value used as Google's OAuth `state` is refused, and an `auth-state:` value used as a code is refused.
12. Cancelling at Google returns `error=access_denied` with `state`, and stores no code.
13. A Viewer deleted between completion and redemption gets the same 400 and no token.
14. An eleventh device retires the least recently used at redemption, whichever kind it is; an unredeemed code retires none.
15. Wrong method, content type or size; cookies sent with the `POST` change nothing and none are set.
16. Expired `native-code:` rows are deleted on the next issue; live ones and `auth-state:` rows stay.
17. The Mac's `flow-native.jsonl` passes, and a cookie sealed without `challenge` completes as a Mac's.

App:

18. A callback with the wrong or no `state`, or no code, is refused without any request being sent.
19. A new `state` and verifier for each attempt; both are dropped on success, cancel or failure, and never logged.
20. Closing the sheet cancels; leaving for another app and returning still signs in; a lost reply says to start again.
21. The release build has no loopback listener on iOS.

## Push notifications: what the API would need (not being built)

- `POST` and `DELETE /api/v1/devices/push`: the APNs token and environment, kept with the device token, and removed
  when that is revoked.
- An APNs sender beside today's web push, using the same Alert rules and levels; APNs signing keys as Worker secrets.
- Payloads carrying the Game and Play ids, so a tap opens them, and a collapse id per Game.
- In the app: Rune's dev branch, for APNs registration (above).
- From the owner: a paid Apple Developer account, an App ID with push enabled, and an APNs key.

## Order

1. Shell, sign-in, live Timeline with logos and photos: **screenshots to the owner before going on.**
2. Game, Play, Player, Team. 3. Predictions. 4. Fantasy. 5. Follows, Alerts, Settings.
