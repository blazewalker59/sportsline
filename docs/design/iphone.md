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

| | A. Loopback, no API change | B. App address and a code, small API change |
|---|---|---|
| How it returns | `http://127.0.0.1:<port>/callback`, as on the Mac; our app is in front, so its listener runs | `sportsline://callback`, which iOS hands to the sheet |
| Viewer switches to a passcode app | iOS may suspend us. On return the app must reopen the same port before the page redirects: a race it can lose, and then they start again | Works: nothing is listening |
| iOS closes the app meanwhile | Starts again | Starts again |
| What the redirect carries | The token itself | A one-use code, useless without a secret the app holds |

**Plan: build on A now, ship on B.** A lets the app be built against today's API. B should be in before anyone
relies on the app, because two-factor sign-in is exactly the case A can lose. The app keeps one `signin.rs`, and only
the return step differs. Neither has been run yet. The token is kept in the iPhone's Keychain either way.

**The API change for B** (proposal only; the backend is mid-cutover, so where it lands is the owner's call):

1. `GET /native/connect` also accepts exactly `redirect=sportsline://callback`, and only with a
   `code_challenge` (PKCE, S256). Loopback stays as it is for the Mac.
2. For that redirect, `/native/connect/complete` returns `?code=…&state=…` in place of the token. The code is the
   pending request signed as its cookie already is, plus the Viewer and the challenge, good for 60 seconds.
3. New `POST /native/connect/token` takes `code` and `code_verifier`, checks both, and mints the device token. The
   request's id is the token's primary key, as now, so a code works once. No new table or migration.
4. Wording: "Mac app" and the default name "Mac" become device-neutral.

A custom scheme needs no Apple account. Another app could claim the same scheme, which is why the token must
never travel in it.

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
