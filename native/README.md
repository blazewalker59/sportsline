# Sportsline for Mac

The live Timeline, Predictions and Fantasy as a native macOS app, built with
[Rune](https://github.com/anomalyco/rune) (GPU-rendered Rust UI). It reads the same API the web
app's data comes from: `/api/v1` and the `/live` WebSocket (docs/api-v1.md, docs/adr/0013).
Separate from the web app: nothing in the web build uses it.

## Install

On a Mac with [Rust](https://rustup.rs) (the pinned toolchain in `rust-toolchain.toml` installs
itself; the first build compiles Rune, a few minutes):

```sh
native/scripts/bundle.sh --install
```

That builds a release, assembles `native/dist/Sportsline.app` (icon, Info.plist, signed with
"Sportsline Local Signing" if it's in your keychain, else ad hoc; see Updates), and installs it into `/Applications`, replacing an older copy safely (Rune's
installer: the new bundle is staged beside the old one, swapped in atomically, and the old one
comes back if the new one doesn't start). It opens the app; afterwards launch it from
/Applications or Spotlight ("Sportsline"). `native/scripts/bundle.sh` alone just builds the
bundle.

The installed app talks to https://sportsline.dev. Sign in with Google: the app opens your
browser, you pick your account, and the browser hands the app a read-only device token, which
it keeps in your Keychain. It's listed on the web's Agents page under "Mac apps", where you can
revoke it. **Sign Out** is in the app menu and the title bar.

## Updates

**Sportsline → Check for Updates…** (also in ⌘K, and Settings › Updates › CHECK NOW) checks
for a newer build; the app also checks at launch and every 6 hours unless Settings › Updates ›
Check automatically is OFF. A newer build opens a sheet with its version, size and notes:
**Install and Relaunch** (Return), **Later** (Esc) or **Skip This Version** (automatic checks
stay quiet about that build). Installing downloads the zip with progress, then the app quits
and comes back as the new version; if the new one doesn't start, the old one is put back and
says why. Settings › Updates shows this copy's version, build, channel and the last check.

**Channels.** Every push to `native-rune` that touches `native/` publishes a **beta** build, every
push to `main` a **stable** one (`.github/workflows/native.yml`, job `release`). A push that leaves
`native/` as the channel's last release has it (only `api/schema/` or a doc changed, say) runs the checks
and publishes nothing. An app follows the
channel it was built for (`SportslineUpdateChannel` in its Info.plist: `bundle.sh` writes
`stable` on main, else `beta`, or `UPDATE_CHANNEL=beta|stable|none`). The build number
(`CFBundleVersion`) is CI's run number and decides what "newer" means; a local `bundle.sh`
build is 0, so any release replaces it. `cargo run` and copies built with `UPDATE_CHANNEL=none`
don't update (the menu item says why).

**A release** (the `release` job, after fmt, clippy and tests pass):

1. `bundle.sh` with `BUILD_NUMBER=$GITHUB_RUN_NUMBER`, signed with the stable identity
   (imported from `NATIVE_SIGNING_P12` into a temporary keychain, deleted after).
2. `ditto -c -k --keepParent` → `Sportsline-<version>-<build>.zip`.
3. `sportsline-update sign` (`src/bin/sportsline-update.rs`, the app's own verification code)
   writes `<channel>.json`: `{schema, channel, version, build, url, size, sha256, signature,
   notes, minimumSystemVersion, publishedAt}`. The notes are the commit subjects under `native/`
   since the channel's last release. It refuses a private key that doesn't match the committed
   `update-key.pub`.
4. A GitHub Release `mac-<channel>-<build>` (a prerelease for beta) with the zip and manifest,
   and the manifest uploaded over the one on the rolling release `mac-<channel>-latest`. The
   app reads that one fixed URL:
   `https://github.com/blazewalker59/sportsline/releases/download/mac-<channel>-latest/<channel>.json`.

Without `NATIVE_UPDATE_KEY` the job publishes nothing (a warning). With it but no signing
identity it fails rather than publish an update installed copies would refuse. The 7-day
`Sportsline-<sha>` artifact from the `native` job is unchanged (ad hoc signed).

**What the app checks** (`src/update/`; any failure stops the update before anything changes):

- the manifest's Ed25519 signature against the public key compiled into the app
  (`update-key.pub`). The signature covers channel, version, build, size, SHA-256 of the zip,
  minimum macOS and SHA-256 of the notes (`Manifest::signed_message`), so whoever can publish
  a GitHub Release still can't ship code, change the notes, or offer another channel's build;
- its channel is the app's, its build is newer, this Mac meets `minimumSystemVersion`;
- the download's size and SHA-256 as it arrives (HTTPS only, at most the signed size);
- the unzipped bundle (staged beside the app in `.Sportsline.app.install-*`): exactly one
  `Sportsline.app`, the same `CFBundleIdentifier` and executable, the signed build (newer than
  the installed one: no downgrades), and `codesign --verify --strict`, with the running app's
  designated requirement when it names a certificate (the same signing identity). An ad-hoc
  signed app can't pin one, so it accepts any intact signature; the Ed25519 check is the root
  of trust either way.

**The swap** follows Rune's install protocol (`scripts/vendor`, in Rust in
`src/update/swap.rs` so the app needs no Python): the `.Sportsline.app.install.lock` flock, one
`renamex_np(RENAME_SWAP)`, the old bundle kept until the new one writes its Rune ready receipt
(30 s; at once if it quits), then swapped back and reopened if it doesn't. The swap runs in a
helper, the old binary started as `sportsline --apply-update PLAN`, after the app quits; it
re-checks the bundle under the lock and takes the signing identity from its own bundle, not
the plan. It logs to `~/Library/Logs/Sportsline/update.log`; the next launch shows what
happened. A copy that can't be replaced where it runs (opened from Downloads, so macOS runs a
read-only translocated copy; a disk image; a folder you can't write) offers **Install in
Applications** when it can, else shows the path to move it from. Offline, the check says so.

**Signing identity.** Ad-hoc signatures change every build, so macOS would ask for Keychain
access after every update and the updater couldn't tell builds from the same developer apart.
`scripts/make-signing-cert.sh` makes a self-signed code-signing identity, "Sportsline Local
Signing" (RSA 3072, 10 years), as `native/.secrets/signing.p12` with its password; `--import`
adds it to your login keychain so `bundle.sh` signs local builds with it too. It isn't trusted
by Gatekeeper: that's fine for updates (the app downloads them itself, so they carry no
quarantine flag) and for local installs, but a copy downloaded with a browser still warns. A
Developer ID Application certificate with notarization (`--options runtime --timestamp`,
`xcrun notarytool`, stapling) replaces it for wider distribution. Switching identities is a
key rotation (below).

**Keys and secrets** (`native/.secrets/` is gitignored; never commit or print its contents):

```sh
native/scripts/make-update-key.sh      # .secrets/update-key (private) + update-key.pub (commit this)
native/scripts/make-signing-cert.sh    # .secrets/signing.p12 + .secrets/signing.p12.password
gh secret set NATIVE_UPDATE_KEY < native/.secrets/update-key
base64 -i native/.secrets/signing.p12 | gh secret set NATIVE_SIGNING_P12
gh secret set NATIVE_SIGNING_P12_PASSWORD < native/.secrets/signing.p12.password
```

**Rotating the update key.** The app accepts a manifest signed by any key in `update-key.pub`,
so a rotation overlaps: (1) `make-update-key.sh --force` makes a new pair, keeps the old private
key as `.secrets/update-key.old` and adds the new public key below the old one; (2) commit
`update-key.pub` and let a release go out on each channel (still signed with the old key, which
is still listed), so installed copies learn the new key; (3) `gh secret set NATIVE_UPDATE_KEY <
native/.secrets/update-key`, so releases are signed with the new key; (4) once every copy runs a
build from step 2, delete the old line and `update-key.old`. If a private key leaked, skip the
overlap: list only the new key, set the secret, delete the releases signed with the old key,
and reinstall copies that can't verify the new key by hand.

**Rotating the signing identity** (or moving to Developer ID) changes the designated
requirement, so installed copies refuse builds from the new identity: reinstall them once with
`bundle.sh --install` (or a downloaded zip) and expect one Keychain prompt. Then update
`NATIVE_SIGNING_P12` and `NATIVE_SIGNING_P12_PASSWORD`.

## Timeline

The Timeline has three tabs: Games, Predictions and Fantasy. Under Games are its filters: All,
★ Following and each League. It opens on All at first, then on the filter last chosen (with
nobody followed, the chip says Follow and leads to Settings). The Scopes behind them come
from the server (`GET /api/v1/viewer`, then `/timeline/scopes`), each page from
`/timeline?scope=…`, and `/live` follows the Follows the server resolved for the Scope shown.
Narrowing to one Prediction or Matchup reads its own page (`scope=prediction:<id>`,
`matchup:<leagueId>`): the server decides what it covers. A Scope that needs setting up (no
Follows yet, no Kalshi or Fantasy link) says so (the page's `setup`) and points to the web app.
What each play and Game has riding on it (★ your Starter, a Leg and its count, the tiles' marks,
"Affects me") is the server's `stakes`; `/live` upserts carry none, so new ones naming a Player
are asked for on `/timeline/stakes`.

The Timeline also has:
- a League's Standings in the pane (`ui/standings.rs`): conference with the playoff lines, division
  and overall; college one conference at a time, and the Top 25. From STANDINGS or S under a
  League, ⌘K, or a Team's place on its page
- a Sports Day picker (the last 30 days)
- Highlights, and "Affects me" (the Plays that move a Starter or a Leg)
- narrowing to one Prediction or Matchup: cards in the hero (`ui/narrowing.rs`) that wrap to as
  many rows as the width needs (a sideways rail past eight). A Matchup's card names its league
  (sport mark, provider), both teams with avatars, the live score with the leader in ink, the
  meter or the categories won, and Starters in play and to go; a Prediction's its title or
  legs, odds and their move since entry, worth and payout, stat progress and its Games' state.
  The "ONLY …" bar over the feed says it in a line. Under Games the board's Games
  are what the Timeline narrows to
- Catch-up since the Read Marker
- Stakes tags on Plays (★ your Starter, the Leg and its count) and marks on Games
- the board as a grid or a row (saved in `~/Library/Application Support/Sportsline/prefs.json`)
- older pages as it scrolls

There's one `/live` socket, as the web's: it asks for every League, and what the Scope and the open
Game don't cover is dropped here, so moving around never opens another. It's replaced when it
stops answering (asked at once when the Mac wakes) or the address it was on goes, waiting longer
each time one doesn't last. Gaps are filled from the server's catch-up cursor:
after every connect the app asks `/timeline/changes?since=` (the page's `cursor`, then the last
applied event's `seq`), pages while `more`, and applies the changes like `/live` frames (Reaction
counts kept from the page). Only `reset: true`, or a server without catch-up, reads the first page
and `/games` again. A Play from the next Sports Day rolls today over.

Keyboard (native-keyboard-spec.md): every control is a labelled Tab stop with a keyboard-only
ring, each row is one roving group, and the Plays are a list. Timeline keys:

| Keys | Action |
|---|---|
| J / K | Next / previous Play |
| ⌥↓ / ⌥↑ | Next / previous Game's Plays |
| ⌘↑ / ⌘↓ | First / last Play |
| Return or → | Open the Game |
| ← | Close the Game |
| N | Go to "New since you looked" |
| [ ] or ⌃Tab / ⌃⇧Tab | Previous / next tab |
| { } (⇧[ ⇧]) | Previous / next Matchup, Prediction or Game (the whole Scope between last and first) |
| ⌘⌫ | Show the whole Scope (Esc too, once nothing else is open) |
| ← → ↑ ↓ Home End in the cards | Move between cards (↑ ↓ a row); Return or Space narrows, Esc widens |
| H | Highlights |
| M | Affects me |
| D | Sports Day picker (← → move through the days) |
| T | Today |
| S | Standings of the League (or open Team's) shown |
| E | React |
| F | Follow |
| G | Board as grid or row |

Two-finger swipes also step through the tabs. The full list is `app::timeline::COMMANDS`,
registered with the app keymap (below).

## Keyboard

One keymap (`src/keys/`) holds every command in the app: its id, name, keys (`rune::Chord`
strings), where it applies and which menu lists it. The key handling, the menu bar, ⌘K, the ⌘/
help and the keycap hints on buttons are all generated from it, so none can drift from the real
binding. Tab and Shift-Tab visit every control in visual order (title bar → the screen's header
→ the list → the pane); F6 / ⇧F6 jump between those regions; the keyboard focus ring is one
Signal ring everywhere, shown only for keyboard focus.

| Keys | Action |
|---|---|
| ⌘1 ⌘2 ⌘3 | Timeline, Predictions, Fantasy |
| ⌘4 ⌘5 | Follows (Settings › Leagues), Alerts |
| ⌘K | Quick Jump: screens, actions (with their keys), and the loaded Games, Teams, Players, Leagues, Predictions, Matchups |
| ⌘F | The screen's search field (college filter, Available players), else Quick Jump |
| ⌘R | Refresh the screen (a Fantasy league or Matchup refreshes itself) |
| ⌘, | Settings |
| ⌘/ | Keyboard Shortcuts: grouped, this pane and screen first, type to filter (by name or key), Return runs one |
| ⌘[ ⌘] | Back / forward in the pane (Play → Player → Team), then through the panes opened before |
| ⌘\ | Close the pane, or open again the one closed last |
| ⌘W | Close Quick Jump, the help, a sheet, then the pane; with none open, the window |
| ⇧⌘L | Light / Graphite |
| ⇧⌘/ | Show shortcuts on buttons (also Settings › Keyboard; hold ⌘ for half a second to see them for a moment) |
| Esc | Close the topmost thing: a sheet, a notice, the pane's step, the pane, a filter |
| F6 / ⇧F6 | Next / previous region |

The menu bar has Edit (Find), View, Go, Timeline, Predictions, Fantasy and Help → Keyboard
Shortcuts, each item with its key and enabled only where it applies. A more specific context
shadows a general one: while the entity pane is open F follows what it shows (at its base Game,
the selected Play), and in a Fantasy Matchup ⌘R refreshes that Matchup; the menu moves the key to
the item that has it.

**Adding a screen's commands** is one line in `keys::REGISTRY`:

```rust
Registry::new(Context::Pane(Pane::Game), Menu::Timeline, crate::app::entity::COMMANDS),
```

with the list in the shared shape (`keys::Command { id, name, keys: &["mod+n"], run: |s, tx| … }`;
`run` returns whether it did anything, so a key it declines passes on). `Context` is where the
keys work (`Anywhere`, `Global`, `Screen(Tab)`, `Pane(Pane)`, `AnyPane`, `Sheet`); a list that
spans several names the others by id prefix in `keys::PLACE_BY_PREFIX` (context and/or menu).
Buttons run commands by id (`keys::run`) and put `ui::keys::hint(id, k)` in their row for the
badge; `ui::keys::shortcut(el, id)` gives assistive technology the key. `cargo test` fails if two
commands that can be live at once, at the same level, share a key.

## Actions

What the web app does, from the Mac (docs/api-v1.md "Actions", docs/adr/0013 "Actions from
native"), each with a fresh `Idempotency-Key` and retried with the same one when that's safe:

- **Account** (on for every Mac): ☆/★ Follow a Team (Game pane) or a Player (open a Play in the
  Game pane), and Leagues (⚙ settings); React to a Play (open it in the Game pane); the Read
  Marker moves up as items scroll into view and is saved 3 seconds after the last one ("New since
  you looked" marks where it stood); League order and which Leagues All shows (⚙).
- **Cash out** (needs "Can cash out" for this Mac on the web's Agents page): from the
  Prediction pane (or C). A single quotes at once (good 30 s, counted down); a Combo asks Kalshi's
  market makers and shows their best quote as it arrives (the request is closed when you leave).
  Sell all, half, or a typed count (in hundredths, no more than held): a typed count shows no
  price and can't be held until its own quote is in. Hold the key, or hold Return or Space, to
  sell; a tap never does, and focus leaving the key stops the hold. A moved price or expired
  quote says so and offers a new one; a sale whose answer is lost is read back, never sent twice.
  **Open in Kalshi** beside it goes to a single's market, or to the portfolio for a Combo.
- **Alert levels** (`account`): Settings › Alerts, for Following, Predictions and Fantasy (the
  latter two once linked). A change shows at once and saves behind; a refusal puts it back.
- **College opt-ins** (`account`): Settings › Leagues lists college Teams (`/follows/teams`),
  with a filter; following one brings its Games into All.

## Predictions, Sharp picks and the Record

- **Sharp picks** (`/sharp`, `/sharp/history`): the day's slate, each pick opening to its fee,
  form, sources and Open in Kalshi; the combo with its legs and "take it under"; the
  picks' record (beat the close, closing line value, return by grade, calibration).
- **Your record** (`/predictions/record/summary`, built on the server): 7D, 30D, all, or two
  days picked (in the Mac's zone); totals, the trend chart, "are you beating the odds?", what's
  worth noticing, and breakdowns by sport, market, combo size and leg.
- **Odds** in the pane: since you got in (`/predictions/{id}?window=life`, with the scoring plays
  that moved them) or the last day.
- **Prices** as cents or multipliers (`/viewer`'s `priceDisplay`; Predictions › Kalshi or
  Settings › Display). Saving it from the Mac waits on a `/api/v1` endpoint: until then it
  holds on this Mac for the session.
- **Appearance**: the Mac's, Light or Graphite (☾/☀ or Settings › Display), and Settings ›
  Keyboard's "Show shortcuts on buttons", remembered on this Mac
  (`~/Library/Application Support/Sportsline/settings.json`; never written by tests or tooling).
- **Keys** (app/commands.rs, registered with the keymap): ↑/↓ or K/J walk the Predictions and the
  pane follows; Return or → opens; ← closes; C cashes out; A asks to approve and R rejects the
  waiting trade; arrows move segmented controls and the custom range's days; sheets keep focus
  and hand it back; Esc closes the sheet, then the pane, and clears the college filter.
- **Agents' trades** (same switch): "Waiting for you" above Predictions; Approve asks first.
- **Roster moves** (needs "Can make roster moves"; ESPN leagues with moves on): in the Matchup
  pane, Drop a Player, or ADD A PLAYER from Available players (search, position, last 15 days,
  sort by column, pages of 50): Add, or Claim when they're on waivers, optionally dropping
  someone. Each asks first.

Without a switch, the screen says which to turn on and opens the Agents page.

## Images

Team logos, player headshots and League marks show wherever the web shows them: the Timeline's
avatars, Game tiles and score lines, the League row, the Game pane's scoreboard and box score,
Play, Player and Team pages (roster headshots, schedule opponents), Prediction cards and the
pane, Sharp picks, Settings' Leagues and Follows, and ⌘K. The URLs are the ones the API already
returns (`TeamRef.logoUrl`, `headshotUrl`, a Follow's `logoUrl`/`headshotUrl`); League marks
are the web's LeagueLogo addresses.

`src/media/` loads them: views ask `media::team_logo(team, size)`, `logo(url, size)`,
`headshot(url, size)` or `league_logo(league, size)` every frame and get decoded pixels once
they're ready, else `None`, and `ui/images.rs` draws the old fallback (team colour, initials) in
the same box, so nothing moves when an image lands or fails. Behind that:

- **Never on the UI thread.** A miss queues the URL once; 4 worker threads fetch, Rune decodes
  (`ImageCache::load_scaled`: SVG rasterized at the size drawn, rasters downsampled), and the
  UI is woken once per batch. A failure is remembered (60 s for transient errors, 6 h for a 404
  or bad bytes), so nothing is refetched every frame.
- **Where from.** Only the image hosts the web's CSP lists, over HTTPS, through the server's
  `/logo` copy (no sign-in needed), falling back to the CDN when the copy refuses the host (403)
  or can't be reached. Light mode asks for a Source's light-background mark first, like the web.
- **Caches.** Decoded pixels per (URL, device-pixel size) in an LRU capped at 96 MB; bytes on
  disk in `~/Library/Caches/Sportsline/images` (100 MB cap, least recently used out first),
  fresh for the response's `max-age`, then revalidated with `If-None-Match` /
  `If-Modified-Since`; a stale copy still shows offline.
- **HiDPI.** Sizes are points; each image is decoded at `size × scale` (a headshot a little
  larger, since the circle crops its sides).

Headless tooling shows images only from `SPORTSLINE_IMAGE_CACHE` (offline, on the view's thread,
so screenshots are deterministic). `cargo test --test all image_fixtures:: -- --ignored` fetches the
demo's real images once into `tests/fixtures/images/real/` (gitignored: they're the leagues',
teams' and Sources' artwork, so the repo doesn't carry them; the tests use generated images):

```sh
SPORTSLINE_IMAGE_CACHE=tests/fixtures/images/real cargo run -- --snap out.png --scene detail --settle
```

`screenshots/images/` was made that way (`fallback-detail.png` without the cache).

## Develop

```sh
cd native
cargo run                 # debug build: talks to http://localhost:3000
cargo run --release       # release build: talks to https://sportsline.dev
cargo test                # unit + headless UI tests (demo data; no server)
cargo clippy --all-targets -- -D warnings && cargo fmt --check
```

**Try the demo** on the sign-in screen (or the app menu) runs on built-in sample data with no
server: a slate of Games with a ticker, linked Predictions and a Fantasy league. It is labelled
DEMO everywhere and never mixes with a signed-in session.

### Environment

| Variable | |
| --- | --- |
| `SPORTSLINE_URL` | Server. Default `https://sportsline.dev` (release), `http://localhost:3000` (debug). Shown in the title bar. |
| `SPORTSLINE_TOKEN` | A developer's override: use this `sl_` token, skip sign-in and the Keychain (never stored). |
| `SPORTSLINE_LOG=1` | Log connection, frames, refetches and sign-in to stderr (tokens are redacted). |
| `SPORTSLINE_IMAGE_CACHE` | Headless tooling only: show images from this cache directory, offline (see Images). |

Debug builds (or `--features dev`) also take:

| Variable | |
| --- | --- |
| `SPORTSLINE_OPENER` | A program run with the connect URL instead of the browser. |
| `SPORTSLINE_CONNECT_URL` | Serve `/native/connect` from elsewhere. |
| `SPORTSLINE_AUTOSIGNIN=1` | Start signing in as soon as the sign-in screen shows. |
| `SPORTSLINE_SELFTEST=1` | After loading, page back once and open a Game, without clicks. |
| `SPORTSLINE_UPDATE_URL` | Read the update manifest from here (plain HTTP allowed on localhost) instead of the channel's release. |

Command line: `sportsline --sign-out` forgets the saved sign-in for `SPORTSLINE_URL`;
`sportsline --probe-live` prints raw `/live` frames (needs `SPORTSLINE_TOKEN`).

### Against the local dev server

Follow "Try it locally" in docs/api-v1.md (`bun run dev`, local D1, a test Viewer + token):

```sh
SPORTSLINE_TOKEN=sl_localNativeTestToken0123456789abcdefghijk cargo run
```

To sign in through the real local `/native/connect` without Google, `scripts/local-connect.sh`
plays the browser and Google (a fresh local session row, Better Auth's signed cookie,
`/native/connect/complete`). The dev server needs stand-in `GOOGLE_CLIENT_ID=x` and
`GOOGLE_CLIENT_SECRET=x` in `.dev.vars` (process env is ignored while `.dev.vars` exists):

```sh
SPORTSLINE_AUTOSIGNIN=1 SPORTSLINE_OPENER=$PWD/scripts/local-connect.sh cargo run   # DENY=1 to test a cancel
```

`scripts/stub-connect.py` stands in for `/native/connect` itself (`SPORTSLINE_CONNECT_URL`).

### Headless tooling

Debug builds take Rune's headless flags. Without `SPORTSLINE_TOKEN` they run the demo; with it,
that server (loading synchronously, as headless time is virtual). Scenes (`--list-scenes`):
`default`, `dark`, `light`, `nhl`, `following`, `scope-fantasy`, `board-row`, `all-plays`, `day-picker`, `past-day`, `predictions-narrow`, `affects-me`, `catch-up`, `catch-up-pane`, `detail`, `detail-dark`, `older`, `live-sim` (a hand-built
frame: Revision, Overturn, Removal, score), `live-real` (waits for a real `/live` frame),
`reconnecting`, `ticking`, `predictions`, `predictions-dark`, `predictions-pane`,
`predictions-pane-combo`, `predictions-pane-dark`, `fantasy`, `fantasy-pane`, `fantasy-league`,
`fantasy-league-pane`, `signin`, `signin-error`, `signin-waiting`, `checking`; actions:
`cash-out`, `cash-out-combo`, `cash-out-asking`, `cash-out-sold`, `cash-out-moved`,
`cash-out-scope`, `trades`, `trade-confirm`, `trades-locked`, `roster`, `roster-drop`,
`roster-locked`, `players`, `players-add`, `settings`, `game-actions`, `notice-scope`
(screenshots in `screenshots/actions/`); Predictions: `sharp`, `record`, `record-custom`,
`multiplier`, `predictions-pane-life`, `predictions-pane-day`, `cash-out-custom`,
`settings-college`, `settings-alerts`, `settings-display`, `settings-keyboard` (screenshots in
`screenshots/predictions/`, 1440×900, `--theme light|dark`); Fantasy extras, each with a `-dark`
twin: `fx-race`, `fx-other`, `fx-category`, `fx-day`, `fx-activity`, `fx-what-if`, `fx-history`,
`fx-who-has`, `fx-who-has-answered`, `fx-bid` (screenshots in `screenshots/fantasy-extras/`); the
Matchup pane against the web's, each with a `-dark` twin: `fx-matchup-nfl`, `fx-matchup-nfl-breakdown`,
`fx-matchup-nfl-bench`, `fx-matchup-nba`, `fx-matchup-nba-today`, `fx-matchup-nba-day`,
`fx-matchup-nba-summary`, `fx-matchup-nba-points` (screenshots in `screenshots/fantasy-web/`, web
references in `screenshots/fantasy-web-ref/`, side by side in `screenshots/fantasy-web/compare/`); the entity pane: `game-visuals` (`-dark`, `-mlb`,
`-nhl`, `-nba`), `game-box` (`-dark`), `play-mlb` (`-dark`), `play-nfl`, `play-nhl` (`-dark`),
`player` (`-dark`), `team` (`-dark`), `team-roster` (`-dark`), `standings` (`-team`, `-nfl`, `-nhl`, `-cfb`) (screenshots in
`screenshots/entities/`; `scripts/pane-scroll.json`, `pane-scroll-end.json` and `box-focus.json`
scroll the pane and show a box-score cell's keyboard focus); the keyboard: `palette`,
`palette-query`, `help`, `help-filter`, `hints`, `hints-predictions`, `hints-pane` (screenshots
in `screenshots/keyboard/`, 1440×900, `--theme light|dark`); updates: `update-available`,
`update-downloading`, `update-installing`, `update-up-to-date`, `update-failed`, `update-offline`,
`update-cant-install`, `update-dev-build`, `update-updated`, `update-rolled-back`, `update-signin`,
`settings-updates` (screenshots in `screenshots/updates/`, 1440×900, light and dark); the
Timeline's narrowing cards, each with a `-dark` twin: `narrow-fantasy`, `narrow-predictions`
(sample NFL Sunday Predictions), `narrow-following` (screenshots in `screenshots/narrowing/`,
1440×900 and 2000×1000).

### The Matchup pane

`ui/matchup.rs` lays a Matchup out as the web's MatchupDetail (src/components/fantasy/MatchupSheet.tsx
and the parts it uses), from Signal's parts in `ui/signal.rs` (keys, wells, the segmented and lean
meters, section labels, lights, avatars, slot chips, manager colors): the league's name with
LEAGUE › and DONE over the two managers' colors; the scoreboard pinned; a category Matchup's days
(‹ › or `[` `]`, the day's name opening every day and the Summary) and categories (the Matchup's
totals or the day's); a points Matchup's race; then the Lineups, a points league's mirrored slot by
slot (Return or a click on a cell opens its breakdown; ⌫ on yours asks to drop) and a category
league's as a box score one side at a time. Beside the list it's 500 wide when the window has room
(else 400); in a narrow window it takes the window and keeps the web sheet's measure.

The demo carries the web's own ESPN test fixtures, read by the web's own `readMatchup`
(`bun native/scripts/fantasy-demo-data.ts` regenerates `src/demo/fantasy/*.json`): an NFL points
Matchup on a Sunday afternoon (`fl_espn_nfl`), an NBA category Matchup (`fl_espn_nba`) and the same
league scored for points (`fl_espn_nba_points`), with a slate of Games for their teams
(`games.json`) that the `fx-matchup-*` scenes add.

Players show their headshots (`media::source::fantasy_headshot`, the web's `headshotOf`: ESPN's by
id, the server's matched `headshot` for another provider, a D/ST's `teamLogo`) through
`images::player_avatar` in Lineup cells, the box score, Scoring leaders, Activity, Who Has?, the
roster, Available players and the move sheet; Game strips show both teams' logos; league cards
and the league page their sport's mark. Meta lines keep the web's color chip (`signal::team_pip`).

### Fantasy extras and local Alerts

`api/fantasy_extras.rs` reads a league's race, category days, other Matchups, Activity, What-if
and History, and Who Has? (decode tests run against the generated `../api/schema/*.json`);
`app/fantasy_extras.rs` holds their state; `ui/fantasy_extras.rs` draws them and lists their
commands (`COMMANDS`, registered with the keymap). `notify.rs` turns `/live`
events and catch-up changes into local notifications with the web's Alert rules (items older
than 15 minutes never alert; each Game is capped) at the account's Alert levels, the same ones
Settings → Alerts (`ui/alerts.rs`) shows and saves; macOS asks permission the first time there's
one to show, and only the bundled `.app` can show them.

Actions against a real server (local only; it puts back what it changes), with a device token
holding `read` and `account`:

```sh
SPORTSLINE_IT_URL=http://localhost:3000 SPORTSLINE_IT_TOKEN=sl_… cargo test --test all live_actions::
```

```sh
cargo run -- --snap out.png --scene predictions-pane --size 1280x800 --chrome --settle
cargo run -- --scene predictions --script scripts/pane-esc.json --tree tree.json --at 2
```

`--chrome` draws the traffic lights and reports anything under them. `screenshots/sizes/` has
every screen with its pane at 1000×700, 1280×800, 1440×900 and 1920×1200; `screenshots/` the
rest (`live-*` from the local server, `mock-*`/`signin*` from the demo and sign-in screens).

### The icon

`icon/AppIcon-1024.png` is the web app's icon (scripts/icons.ts: the dot S on black) drawn on
Apple's macOS shape by `icon/make-icon.swift`; `icon/build-icon.sh` makes `Sportsline.icns`
from it with `sips` and `iconutil` (`--master` redraws the master first). Both are committed.

## Code

- `src/api/`: the v1 types (hand-written against `../api/schema/*.json`) and the HTTP client.
- `src/timeline.rs`: Timeline items and Games merged by id (port of src/lib/timeline/merge.ts).
- `src/backend.rs`: `Request`s and `Response`s; a worker thread per signed-in session (answers
  arrive through `AppHandle::update`), inline for tooling and tests, or the demo.
- `src/live.rs`: the `/live` socket: 25s ping, jittered backoff, catch-up from the cursor after
  every connect (`catch_up`), frames already caught up dropped (`fresh`).
- `src/auth.rs`: the loopback sign-in and the Keychain (`rune::credentials`).
- `src/media/`: logos and headshots (loader, disk cache, `/logo` routing); `src/ui/images.rs` draws them.
- `src/api/actions.rs`: the action types and the one POST client (idempotency keys, retries,
  409/422/403 handling); `src/cashout.rs`: cash out as a state machine.
- `src/app/`: state, actions, and the one reducer every answer goes through (`State::apply`,
  `app/act.rs` for actions); sign-in; tooling scenes.
- `src/keys/`: the keymap (`REGISTRY`, contexts, dispatch from the capture hook and `on_key`),
  the menu bar it generates, ⌘K (`palette.rs`), the ⌘/ help's groups (`help.rs`), the pane's
  history for ⌘[ ⌘] (`history.rs`); `src/ui/keys.rs` draws the keycap, hints, Quick Jump and
  the help. `tests/all/keymap.rs`: key sequences across the app.
- `src/ui/`: the views: theme (Signal tokens and primitives), the title bar and split pane
  (`ui/mod.rs`), Timeline, Predictions, Fantasy, sign-in.
- The entity pane (Play → Player → Team → Game, with back and forward in the split pane):
  `src/api/{plays,players,teams,entity,detail}.rs` (the `/api/v1` entity reads and the typed
  per-League Play detail and Situation), `src/app/entity.rs` (the pane's history, its reducer,
  the Player's 30 s live re-read, its keys and `COMMANDS`, the command list buttons are bound
  to), `src/ui/{entity,game,play,player,team,boxscore,charts,field}.rs` (the views: the Game's
  Situation, linescore, flow chart, box score and Plays by segment; Play detail with the strike
  zone, bases and rink; Player and Team pages), `src/demo/entities.rs` (their demo data) and
  `tests/all/entities.rs` (keyboard, focus and layout).
- `src/demo.rs`: demo data, as API types.
- `tests/all/ui.rs`: headless UI tests on the whole app (layout at five window sizes, panes, Esc);
  `tests/all/keyboard.rs`: key sequences on the Predictions screens, the cash-out sheet and Settings.
- `src/api/{sharp,record,alerts}.rs`, `src/app/{extras,commands}.rs`, `src/ui/{sharp,record,
  settings,alerts}.rs`: Sharp picks, the Record, odds, Alerts, college opt-ins and display
  settings. `tests/fixtures/schema/` holds copies of the schemas they're typed against (from the
  API branches); once those merge, point the tests at `../api/schema/` and drop the copies.
- `scripts/bundle.sh`: the app bundle; `scripts/vendor/`: Rune's installer (MIT), with an
  `--applications DIR` option added.
- `src/update/`: in-app updates (README "Updates"): `manifest.rs` and `sig.rs` (the signed
  manifest), `bundle.rs` (Info.plist, code signature, writability), `install.rs` (download,
  unzip, checks, staging), `swap.rs` (lock, exchange, rollback), `helper.rs` (`--apply-update`),
  `scenes.rs`; `src/ui/updates.rs` (the sheet, Settings › Updates); `src/bin/sportsline-update.rs`
  (key pair, sign, verify); `scripts/make-update-key.sh`, `scripts/make-signing-cert.sh`;
  `tests/all/updates.rs` (the sheet's keys, the menu item, Settings).

Rune is pinned to `dev` rev `d8d023646447a5d64c9ee0eac125885314c74e19`, shared with the iPhone
app. When bumping it, change `rune` and `rune-notify` in `Cargo.toml` together. Rune needs no
`[patch.crates-io]` entries. Check its macOS and iOS CI at the rev first: `dev` often has failing
macOS tests, and a run can look clean because its test shards stopped early.

## Known gaps

Not production-ready yet, and not fixed in this round:

- **Signing**: releases are signed with the self-signed "Sportsline Local Signing" identity
  (README "Updates"), local builds with it when it's imported, else ad hoc. A distributed build
  needs a Developer ID Application identity (`SIGN_IDENTITY=…`, `--options runtime --timestamp`),
  notarization (`xcrun notarytool`) and stapling; Gatekeeper warns about a downloaded copy until
  then.
- **Keychain across builds**: the token lives in the login keychain with the default access
  list, which trusts the signature that saved it. Builds signed with the same identity keep that
  trust; an ad-hoc build (or switching between `cargo run` and the bundle, or to the identity
  the first time) makes macOS ask once to allow access to "dev.sportsline.native …" (choose
  Always Allow), or, if denied, the app shows the sign-in screen. Not exercised end to end here,
  to avoid Keychain prompts on the build machine.
- **Notifications**: none yet.
- **Past days**: a Sports Day the server never loaded comes back empty (the web asks the
  server to backfill it; `/api/v1` has no way to yet).
- **Servers**: this build needs a server with narrowing and Stakes (`scope=prediction:`,
  `stakes`, `/timeline/stakes`, `/viewer`); there's no fallback for older ones.
- **Stakes**: a play's Leg count is as the server read it (on its page, or when it arrived), not
  refreshed as the Leg moves.
- **Live**: the open Game's socket reads its Game Detail again after a drop (no catch-up per
  Game); Reaction counts don't move until the page is read again.
- **Predictions**: no live Progress updates; the odds chart has no tap-for-the-nearest-play or
  overview scrubber (the web's); the price display can't be saved to the account from the Mac
  yet (no endpoint).
- **Keyboard**: shortcuts aren't user-configurable yet (the keymap is data; a settings file
  could override `keys`). The menu's key equivalents are AppKit's, matched by the character
  typed, while in-app keys follow the layout through `Chord::matches_tx`; on unusual layouts a
  symbol key (⌘[ ⌘\ ⇧⌘/) may need its US position. Fantasy has no list walking (↑↓ J K) of its
  own yet.
- **Fantasy**: other Matchups in a league are scores only (their Lineups aren't served by
  `/api/v1`); no category day-by-day, Who Has or history. Lineup changes (start/sit) aren't
  offered: the server's moves are add, claim and drop. No FAAB bid on claims yet.
- **Reactions**: `/api/v1` sets them but doesn't serve tallies, so the Mac shows only the
  Reactions it made this session, not counts or ones made elsewhere.
- **Actions across a relaunch**: an action's Idempotency-Key lives in memory; if the app quits
  mid-request, its retry after relaunch is a new action (cash outs and moves still can't repeat:
  each carries its own id).
- **Hold to confirm** needs a pointer; a keyboard or VoiceOver user can't hold the key yet.
- **Agents' trades**: pending ones only (no history, limits or the trade key itself).
- **Assets**: no team logos or headshots (colours and abbreviations stand in).
- **Accessibility**: roles and labels are set, but VoiceOver hasn't been walked through.
- **Rate limits**: 429s are shown, not retried with `Retry-After`.
- **Updates**: not yet run end to end through the GUI against a published release (no release
  exists yet; tested: manifest, signatures, download and checks against a local server, bundle
  checks with real signatures, and the helper's swap, relaunch and rollback with stand-in
  bundles). The manifest is replaced with `--clobber`, so a check in that moment gets a 404
  (shown as "not published yet"; the next check finds it). No delta updates; the whole zip
  (~20 MB) downloads each time. The Installing state's CLOSE does nothing (the swap is seconds).
