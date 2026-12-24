# The owner's iPhone Live Activity, through Hark, from one Durable Object

_Superseded by ADR 0015: Live Activities are retired. The `LiveActivity` class, its endpoints and settings screen are gone; this record stays as the history of how they worked._

The owner wants the most important live thing on their iPhone's Lock Screen and Dynamic Island, without an iOS app of our own. Hark (hark.fyi) drives a Live Activity from a webhook: start, partial update, end. Its rules shape everything here. There is one Hark card per phone (a second start is a 409 `ACTIVE_ACTIVITY_CONFLICT` unless it `replace`s). Starts alert the phone, while updates and ends are silent. The budget is 300 requests a minute per service, shared with every other notification that service sends. iOS silently drops rapid push-to-starts, after which every update fails, and an activity lives at most eight hours.

## Decision

**One `LiveActivity` Durable Object per Viewer** (named by their id) is the single writer of that one card. It holds the activity's id, what the card last said, the focus, and every pacing timestamp: last start, last send, the last minute's requests, backoff. So no two requests race, nothing starts twice, and a restart resumes where it left off. ViewerSync (ADR 0005) was the other candidate. Its alarm is a minute-scale task loop with per-task backoff, and the card needs seconds-scale reactions to plays plus coalescing timers of its own. Mixing the two would make Hark's failures and pacing ViewerSync's problem and slow every Viewer's syncing with Hark round trips. The new class costs a migration tag (`v4`).

**Driven by the live pipeline, and checked by an alarm.** LiveGame already diffs every poll. The Live Activity asks each LiveGame that could take the focus to signal it (`watchActivity(viewerId, until)`, renewed every few minutes, lapsing on its own). After a poll that changed the status, score or clock, or produced a fresh Play worth showing, the LiveGame sends a small `GameSignal`. That covers an Alert candidate (`isAlertCandidate`, push/alerts.ts) or a Notable Play. A quiet poll sends nothing. The object's own alarm re-reads the owner's Stakes from D1 each minute while something is live (every five otherwise). It catches anything a signal missed and moves the focus. Signals only patch the score and clock in memory, so they never read D1.

**Focus** (`focus.ts`). In `auto`, the owner's Stakes rank live Games, the same Stakes the Timeline tags (stakes.ts):
- A Prediction scores 60. Own Fantasy Starters score 50 plus 2 each, up to 8. A team Follow scores 35, and only the opponent's Starters 30. Clutch adds 40 to a staked Game and 30 to a followed one.
- A Fantasy Matchup scores 20 to 29 while its Starters play or between their Games.
- League Follows and Games with no stake never take the slot.

Clutch is read from the Situation (`isClutch`): the last five minutes of regulation or overtime, within 8 points in football, 5 in basketball (the NBA Alert rule), 1 goal in hockey, or MLB's 9th on within 3 runs.

The focus has hysteresis. A switch needs a rank 15 higher and 5 minutes held, unless the focus is gone. A focus that's ending is always seen through. A pinned Game or Matchup (`game`, `fantasy`) shows whenever it's on, and `off` ends the card. A focus switch repaints the same card by update: silent, and outside the push-to-start budget.

**Cards** (`format.ts`) are fitted to Hark's limits. The title is up to 80 characters, e.g. "KC @ DEN". The status is up to 60, e.g. "KC 20 – 24 DEN · Q4 1:42"; the clock is dropped before anything is cut. The detail is up to 240: a Play from the last 3 minutes, the stake line ("Chiefs to win: 64% · Kelce +10.8 fantasy"), or down and distance. Progress is how far through regulation the Game is. The accent is the leading (or home) team's colour, its secondary when the primary is too dark for a Lock Screen. The symbol is `build` while live, `warning` in Clutch, and `success` at the Final. A Matchup shows "You 83.3 – 114.2 Opp", then "5 in play · 1 to go · proj 121.4–118.0", with progress as the share of the day's Starters' Games played. A Final ends with its status and symbol sent explicitly, because Hark's end defaults would overwrite them, and stays up 15 minutes (`dismissAfterSeconds: 900`). The style is the owner's choice, `hero` by default.

**Pacing** (`pacing.ts`, `engine.ts`): one request per step.
- A change is major (score, period, a Play, a new focus) or minor (clock, odds, Fantasy points). Major changes wait 10 seconds since the last send (30 in basketball). Minor ones wait 3 minutes.
- A burst coalesces into one update carrying the latest card, with only the changed fields.
- There is a cap of 20 requests in any minute, and starts are at least a minute apart.
- After a Final, the next thing waits 3 minutes. With nothing to show, the card ends after 5.
- The card renews under the same key 10 minutes before the 8-hour expiry.
- Every write carries an Idempotency-Key built from the activity, a count of successful writes and the body. A retry of the same write replays safely, and a changed body never collides.

**Hark's answers:**
- On a start, a 409 naming our own activity (we lost track of it) is adopted and repainted.
- A 409 without one is another integration's card. `auto` never displaces it and looks again in 5 minutes. Only a deliberate start replaces: a settings change, the test, or the eight-hour renewal.
- On an update or end, a 409 or 404 means the card is terminal, so it's forgotten and a fresh start follows. How soon depends on how it ended, since every start alerts the phone:
  - A card no iPhone took (its start answered `accepted: 0`; Hark ends a device-less activity at once) waits 1, 2, 4, then every 5 minutes. No device means no alert, and Hark's device token comes back on its own, so the wait stays short. On 2026-12-19 this case restarted every minute, silently, for a whole game.
  - A card the phone took that ended before any update reached it, within 5 minutes of its start, is a quick end: the start gap once, then 5, 10, 20, at most 30 minutes.
  - A card that lived (an update reached it) restarts after the start gap, as it always did.
  - A settings change or the test starts at once, whatever the wait.
  - Five starts no iPhone took in a row, or three quick ends, go through `reportError` once.
- A 409 naming a sequence conflict isn't terminal: the whole card is repainted onto the same activity. One naming the Idempotency-Key moves to a fresh key and tries again.
- A 429 waits `retryAfterSeconds`. A 5xx, network failure or 202 backs off from 15 seconds, doubling to 10 minutes. Another 4xx waits 10 minutes. An unknown webhook waits 30 minutes.
- Three failures in a row, or an unknown webhook, go through `reportError` (ADR 0005).

**Delivery, not just acceptance.** A smoke test against the real API found that right after a push-to-start the iPhone hasn't yet registered the card's update token. Hark stores an update sent then, and advances its sequence, but delivers it to no device: a 200 with `accepted: 0`. An update about 20 seconds later landed. So:
- The first update or end waits 20 seconds after a start (`FIRST_UPDATE_DELAY_MS`). Changes meanwhile coalesce.
- An update answered `accepted: 0` isn't counted as sent. Its content stays pending and is retried after 10, 20, 40, 80 seconds, then every 2 minutes. Each retry is a new request with a new Idempotency-Key (the key counts undelivered tries), because a replay of the same key would only return the stored answer. A retry carries the whole card, so the first push that lands repaints everything.
- After 150 seconds without a delivery, the start is taken as dropped by iOS (Hark's `MissingUpdateToken`). The card is started again under the same key with `replace: true`, still at least a minute after the last start. After two such restarts it waits 15 minutes. Every restart is in the status and last error and is reported, and the admins are pushed once restarting hasn't helped.
- An end answered `accepted: 0` is retried the same way, 4 tries in all. If it never lands, it's given up and noted. The card then shows its last delivered state until it expires, at most eight hours after its start.

**Owner only, built to widen.** The webhook is the owner's Worker secret `HARK_WEBHOOK_URL`. `harkWebhookFor(env, viewer)` is the one place that resolves it, for an admin (`ADMIN_ADDRESSES`) only. The settings (`live_activity_settings`, migration 0040) and `/api/v1/live-activity` answer 403 to anyone else. A per-Viewer webhook would be a sealed column, encrypted like a Kalshi key (ADR 0003), read in `harkWebhookFor`. Nothing else changes. The URL is a credential: `redact` masks `whk_…` and `/hooks/…` in every error, status and log line.

**Off until turned on.** With no settings row the mode is `off`, so deploying this sends nothing. The settings screen offers `auto` first.

## Considered Options

- **Inside ViewerSync.** Covered above: a different clock, and Hark's failures would leak into the sync loop.
- **Push every LiveGame change to the Viewer's object without registration.** LiveGame doesn't know who cares. Asking D1 each poll costs a read per Game every few seconds, while a lapsing registration costs nothing when nobody watches.
- **Always `replace: true`.** Simpler, but the owner's other Hark integrations (coding agents, deploys) would lose their card to a ballgame. Their card wins until it ends.
- **A new start on each focus switch.** It would alert every time, spend the push-to-start budget, and risk iOS dropping the start. An update repaints silently.

## Consequences

- Cost per Game shown: about 1 start, 1 end, a major update per score, period or Play (at most one per 10–30 seconds), and a clock refresh every 3 minutes. An NFL game is about 80–150 requests, and a busy NBA game at most about 2 a minute. That's far under Hark's 300 a minute, with one alert (the start) per card.
- D1 reads: one Stakes read a minute while something's live, five-minutely otherwise (a single Games query when nothing is), and nothing when the mode is off.
- If iOS drops a start, updates come back `accepted: 0`. About two and a half minutes later the card restarts, which alerts the phone again. Starts stay a minute apart to make that rare, and the settings screen shows it in the status and last error.
- An end that never lands leaves the last delivered card up until it expires (at most eight hours); its score may be stale.
- The Scheduler's ten-minute sweep restarts any Live Activity left on whose alarm was lost.
- Native: `GET`/`POST /api/v1/live-activity` and `POST /api/v1/live-activity/test` (`account`) carry the same settings. The Mac app has no screen for them yet.
