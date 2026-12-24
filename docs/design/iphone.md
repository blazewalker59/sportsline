# Sportsline for iPhone: design note

The iPhone app is the Mac app's Rust code with a phone front end, drawn by Rune. It reads the same
`/api/v1` and `/live` (docs/api-v1.md, ADR 0013). It looks like the web app at phone width, in Signal
(docs/design/signal.md), and behaves like an iPhone app. Live Activities stay out (ADR 0015).

## One codebase, two front ends

```
native/                    the `sportsline` library, and the Mac app's binary
  src/api live timeline backend media auth demo cashout prefs net      shared, unchanged
  src/app                  shared: `State`, what the Viewer can do, the reducer
  src/ui                   shared parts (theme, signal, images, charts, field, format, box score…)
                           and the Mac's screens
  src/keys update notify   the Mac's
native/ios/                a new crate, `sportsline-ios`: the phone's shell and screens
  src/lib.rs               the app: `Phone` state around the shared `State`, tabs, navigation
  src/screens/             timeline, game, play, player, team, predictions, fantasy, settings
  src/signin.rs            the system sign-in sheet (the only iOS-specific calls)
  scripts/                 bundle for the simulator, run, screenshot
```

- **One library, not a set of crates.** `State` ties api, live, timeline, predictions and fantasy together
  already, and both apps want all of it. Splitting it into crates would move about 38,000 lines while the
  Mac app ships from them, for no gain. `native/ios` depends on the library by path.
- **The Mac app doesn't change shape.** Its binary, bundle script and release workflow stay as they are.
  Shared code gets small, behaviour-neutral edits: a part made public, or a Mac-only call put
  behind `cfg(target_os = "macos")` (updates, the menu bar, `scutil`, local notifications).
- **A part is shared when both want it the same.** A phone screen that needs another layout is written in
  `native/ios` from the shared parts; the Mac's version isn't given switches for it.
- **Checks:** the Mac's `cargo fmt`, `clippy` and tests run on every commit here. The phone's screens get
  headless tests at 375 and 390 points, in light and dark, and simulator screenshots.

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

## Sign-in: no API change needed to start

The server sends the token only to `http://127.0.0.1:<port>/callback` (`src/lib/native/connect.ts`). That can work
on iOS as it is. `ASWebAuthenticationSession` shows Google's page in a system sheet while our app stays in front,
so the app's own listener keeps running, receives the token and closes the sheet. The token goes in the iPhone's
Keychain. To be proven in the simulator against the sandbox, then once on a real iPhone.

It is weaker if the Viewer leaves the app mid-way (for a password manager or a two-factor code), because iOS
suspends the listener. **Smallest API change, when the backend is free** (proposal only):

1. `validRedirect` also accepts exactly `sportsline://callback`.
2. For that redirect only, the app sends a PKCE `code_challenge`, and gets back a one-use code to exchange at
   `POST /native/connect/token`. Another app can claim the same scheme, so the token itself must never travel in it.
3. Wording: `Sportsline for Mac`, "Mac apps" and the "Mac" default name become device-neutral.

## Push notifications: what the API would need (not being built)

- `POST` and `DELETE /api/v1/devices/push`: the APNs token and environment, kept with the device token, and removed
  when that is revoked.
- An APNs sender beside today's web push, using the same Alert rules and levels; APNs signing keys as Worker secrets.
- Payloads carrying the Game and Play ids, so a tap opens them, and a collapse id per Game.
- From the owner: a paid Apple Developer account, an App ID with push enabled, and an APNs key.

## Order

1. Shell, sign-in, live Timeline with logos and photos: **screenshots to the owner before going on.**
2. Game, Play, Player, Team. 3. Predictions. 4. Fantasy. 5. Follows, Alerts, Settings.
