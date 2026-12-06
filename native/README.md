# Sportsline native (experimental)

A throwaway macOS client for the Sportsline live Timeline, built with
[Rune](https://github.com/anomalyco/rune) (GPU-rendered Rust UI). It reads the same API the web
app's data comes from: `/api/v1` and the `/live` WebSocket (docs/api-v1.md, docs/adr/0013).
Optional and separate from the web app: nothing in the web build or CI uses it.

Requires Rust via [rustup](https://rustup.rs); the pinned toolchain (`rust-toolchain.toml`)
installs itself. The first build compiles Rune (a few minutes).

## Run it

```sh
cd native
cargo run --release
```

With no saved sign-in, the app opens on a sign-in screen:

- **Sign in with Google** binds a one-shot listener on `127.0.0.1:<random port>`, opens your
  browser on `$SPORTSLINE_URL/native/connect?redirect=http://127.0.0.1:<port>/callback&state=<random>`,
  and waits (5 minutes, or until Cancel) for the server to redirect back with
  `?token=sl_…&state=…`. The app checks `state`, answers the tab with "Signed in — you can
  close this tab", comes to the front, checks the token with `/api/v1/me` and keeps it in the
  macOS Keychain (service `dev.sportsline.native <server URL>`, so each server has its own).
  Later launches use it without asking. A token the server rejects (401) is forgotten and the
  sign-in screen comes back.
- **Use mock data** runs on a hard-coded slate with a ticker that posts a Play every 4 seconds;
  no server needed.

**Sign Out** is in the app menu (and the SIGN OUT key in the header): it ends the session and
removes the Keychain item. `cargo run --release -- --sign-out` does the same from the shell.

### Environment

| Variable | |
| --- | --- |
| `SPORTSLINE_URL` | Server, default `http://localhost:3000`. |
| `SPORTSLINE_TOKEN` | Dev override: use this `sl_` token, skip the sign-in screen and Keychain. |
| `SPORTSLINE_LOG=1` | Log connection, frames, refetches and sign-in to stderr. |
| `SPORTSLINE_CONNECT_URL` | Dev: serve `/native/connect` from elsewhere (e.g. the stub below). |
| `SPORTSLINE_OPENER` | Dev: run this command with the connect URL instead of opening the browser. |
| `SPORTSLINE_SELFTEST=1` | Dev: after loading, fetch an older page and open a Game, without clicks. |

### Against the local dev server

Follow "Try it locally" in docs/api-v1.md (`bun run dev`, local D1, a test Viewer + token), then
either sign in through the app (needs the server's `/native/connect` and Google credentials in
`.dev.vars`) or skip sign-in with the test token:

```sh
SPORTSLINE_TOKEN=sl_localNativeTestToken0123456789abcdefghijk cargo run --release
```

Until `/native/connect` exists, `scripts/stub-connect.py` stands in for it (no Google; it
redirects straight back with the token you give it):

```sh
STUB_TOKEN=sl_localNativeTestToken0123456789abcdefghijk python3 scripts/stub-connect.py 3001 &
SPORTSLINE_CONNECT_URL=http://127.0.0.1:3001 cargo run --release
```

### Against production (not done)

`SPORTSLINE_URL=https://sportsline.dev cargo run --release` and Sign in with Google, once
production serves `/native/connect`; or `SPORTSLINE_TOKEN=` a real `sl_` token from the Agents
page. Nothing here has been pointed at production. Each token gets 60 `/api/v1` requests a minute;
the app makes 3 at launch, 2 per reconnect, 1 per older page and per Game opened.

## What it does

- **Timeline** (`/me` → `/timeline` → `/games`): the All Scope (`league:<l>` for each visible,
  non-college League in `/me`'s order) and a tab per League, filtered on the client from All's
  items. LOAD OLDER at the bottom pages back with `nextBefore`.
- **Live**: `/live?follows=…&routine=1` on its own thread, ping every 25s, jittered backoff to
  30s, and after every reconnect a refetch of the first page and `/games`, merged by id.
  Upserts replace in place (Revisions marked "updated"), Overturned Plays are struck through,
  Overturn items show as their own card, Removals drop the item, `game` events update tiles.
- **Game Detail** (`/games/{id}`): scoreboard, Situation, linescore and every Play; it takes the
  same live events for its Game.
- **Connection status**: LIVE / CONNECTING / RECONNECTING · n / OFFLINE / MOCK in the header.

Gaps against the web app: no Following, Predictions or Fantasy Scopes; no college opt-ins; a
League tab shows All's items rather than refetching its own Scope (fine while All is the union
of those Leagues, wrong for a hidden League); paging is a button, not on scroll; no Read Marker,
Highlights, box-score tables, team logos or Sports Day picker; Game Detail doesn't open its
own `/live?game=` socket.

## Code

- `src/api.rs`: serde types for the v1 slice, the blocking client (ureq), `follows` for All.
- `src/model.rs`: merge by id, ordering (port of src/lib/timeline/merge.ts).
- `src/net.rs`: boot, worker thread, `/live` loop (tungstenite), all landing in Rune state
  through `AppHandle::update`; each sign-in is a session, and sign-out ends its threads.
- `src/auth.rs`: loopback sign-in and the Keychain (`rune::credentials`).
- `src/mock.rs`: mock mode's data, as API types.
- `src/main.rs`: state, views, scenes.

`cargo test` deserializes real responses recorded from the local server
(`tests/fixtures/`, including a real `/live` frame), checks the types' field names against
`../api/schema/*.json`, and drives the loopback callback.

## Headless screenshots

Debug builds take Rune's headless flags. Scenes (`--list-scenes`): `default`, `dark`, `light`,
`nhl`, `nba`, `detail`, `detail-dark`, `older`, `live-sim` (a hand-built frame with a Revision,
Overturn, Removal and Score), `live-real` (waits up to 90s for a real `/live` frame with an
upsert), `reconnecting`, `ticking`, `signin`, `signin-error`, `signin-waiting`. Headless runs
load synchronously and use an in-memory credential store.

```sh
SPORTSLINE_TOKEN=sl_… cargo run -- --snap screenshots/live-detail.png --scene detail --settle
cargo run -- --scene signin --script scripts/use-mock.json --snap out.png --at 1
cargo run -- --probe-live   # print raw /live frames (needs SPORTSLINE_TOKEN)
```

`screenshots/live-*` are from the local dev server on 2026-12-05 (live NHL games),
`screenshots/signin*` the sign-in screens, `screenshots/mock-*` mock mode; the numbered ones are
from the earlier mock-only spike.

Rune is pinned to `dev` rev `804d4a0910a3ed623ff244e72fc20490cdb98ce3`. When bumping it,
update every line in `[patch.crates-io]` in `Cargo.toml` to the same rev.
