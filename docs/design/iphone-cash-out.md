# Cash out on the iPhone

**Status: approved to build, against the stand-in Kalshi only. No build that can be installed contains it until the
owner approves the finished screens and test results. Decided: a Prediction stays locked while its sale can't be confirmed
(with the way out below), and no Face ID at first, with room left for it before the hold.**

It sells through the same `/api/v1` calls and server checks as the Mac app (docs/adr/0012, docs/api-v1.md). What's
new is on the phone's side: iOS can stop the app in the middle of a sale, so the sale has to outlive the app.

## What the Viewer does

1. **Cash out**, beside Open in Kalshi, on an open Prediction. It opens a sheet and asks for a price.
2. The sheet shows how many contracts (all, half, or a number), the price, Kalshi's fee, what they'd get, and for a
   single the worst price it could sell at. A Combo waits for a market maker's price.
3. **Hold to confirm**, 0.9 seconds, with a ring that fills. Letting go early does nothing, and
   if the app stalls for half a second the hold starts over. VoiceOver asks once more instead.
4. The outcome: sold, partly sold, not sold, couldn't sell, or still checking.

## The web's safeguards, all kept

| Safeguard | Where it's enforced |
|---|---|
| A single is immediate-or-cancel and reduce-only: it can't buy, flip a position or leave an order resting | Server |
| Worst price 2¢ under the price shown; refused if it's more than 5¢ under the bid at that moment | Server |
| A Combo's quote must still be open at no worse a price than was shown | Server |
| A Combo's position is read again just before accepting, and never more than that is sold | Server |
| No more contracts than are held | Phone and server |
| A single's price lasts 30 seconds. A Combo waits 45 seconds for a price, and its request lasts 5 minutes | Phone and server |
| Recorded before it's sent, under one id, and never sent twice | Server |
| Hold to confirm | Phone |

## When the price moves

The server answers `price_moved` or `quote_expired`, and nothing was sent. The sheet says "The price moved before it
sold. Nothing was sold." and offers **Look again**, which asks for a new price and needs a new hold. The phone never
accepts a new price by itself. When a price runs out on screen, the confirm key goes.

Coming back to the app with a price on screen always asks again, even if the price has seconds left.

## When the answer is lost

No answer is never shown as a failure, and never leads to a second sale. The sheet says "Checking with Kalshi" and reads
the cash out's record after 1, 2, 4 and 8 seconds, then every 15, for 5 minutes, as the web does. After that: "Couldn't
confirm. It may have sold. Cash out is locked until this settles."

The server looks up a lost sale on Kalshi itself after about 3 minutes, whether or not the app is open.

## If the app stops, or the connection drops

The Mac app keeps the sale's ids only in memory. The phone needs more:

- **Written down first.** Before the sale is sent, the phone saves its cash out id, `Idempotency-Key`, Prediction, count,
  price and time to a file. If that can't be saved, the sale isn't sent. The file holds no token.
- **While the app is running**, a dropped connection is retried with the same key, so the server replays its answer or
  returns the record. It can't run the sale twice.
- **After a restart the phone only reads.** It never sends a sale on launch. It reads the saved id's record and says what
  happened, wherever the Viewer is in the app.
- **No record found** can mean the sale never arrived, or that it's still on its way. The web takes it as "nothing was
  sent". The phone waits until 2 minutes after sending, when the server also gives up on a request, before saying so.
- **One at a time.** While a sale is unsettled, that Prediction shows "Checking" in place of Cash out. A new sale can't
  start on this phone until the record settles, or the Viewer unlocks it (below).
- **Leaving a Combo's sheet** closes its request. If iOS stops the app first, the request ends by itself in 5 minutes,
  and nothing can sell without a hold.
- **Signing out** keeps an unsettled sale in the file under its Viewer, so signing in again doesn't unlock it. No one
  else signed in here sees it.

| Stopped… | On return |
|---|---|
| Before the file is saved | Nothing was sent |
| Saved, but never sent | No record: "Nothing was sold", 2 minutes after |
| Sent, answer lost | The record says: sold, partly, not sold, or still checking |
| After the answer, before it was shown | The same record, shown once |

## If it never settles

The lock always has a way out, but only the Viewer can take it, and never before **15 minutes** after the sale was sent.

| Since it was sent | What the phone does |
|---|---|
| 0 to 5 minutes | Reads the record on the schedule above. "Checking with Kalshi" |
| 5 to 15 minutes | "Couldn't confirm", with Open in Kalshi. Still locked. Reads the record every minute while it's on screen, and whenever the app opens |
| From 15 minutes | Offers **Check and unlock** |

Fifteen minutes is well past anything that could still sell: the server gives up on a request after 2 minutes, a
single's order fills or cancels at once, a Combo's request closes after 5 minutes and an accepted one executes within
seconds. It also leaves the server several tries at settling it, which start after 3 minutes.

**Check and unlock** does this, in order:

1. Reads the record once more. If it has settled, it shows the outcome and unlocks by itself. Nothing else is asked.
2. Has the server read the position from Kalshi now, and shows it beside what was held before and what it
   tried to sell: "It probably sold." If Kalshi can't be read, it stays locked and says so; nothing could
   be sold then anyway.
3. Asks the Viewer to look on Kalshi, with Open in Kalshi, and then to hold **I've checked Kalshi**. Nothing else unlocks
   it: not time, a restart, or signing in again. The position shown must be under a minute old, or it's read again.

Unlocking sends nothing. It only brings Cash out back, which starts over: a new price, a new id, a new hold, and the count
set to what Kalshi shows now. The phone keeps reading the old record for a day, and says so if it settles after all.

**Why the counts matter.** For a sale of everything held, the server's checks are enough: a second one can't sell what's
gone. For **part** of a position they aren't. If half did sell, selling "half" again is a valid sale of the other half.
Only seeing the count drop prevents that, so the phone never offers the old count again.

| | Single | Combo |
|---|---|---|
| First sale after 15 minutes | Its order has filled or been cancelled; it can't fill later | Its request is closed and its quote has executed or lapsed |
| Position at unlock | Kalshi's, through `POST /predictions/sync` (PR 123), then `/predictions` | The same |
| Selling again | A new price. Reduce-only stops it passing what's held on Kalshi | A new request; the server closes any old one of ours on that market first |
| Held-count check | Against the server's last read, so the read at unlock matters | Against Kalshi itself, when asking and again just before accepting. This stands in for reduce-only, which a quote doesn't have |
| Only asking for quotes, nothing held to confirm | Doesn't arise | Never locks: nothing was sold, and it expires by itself |

This needs PR 123. Until it's live, a position can be up to 5 minutes old, so the phone would wait for a read made after
**Check and unlock** was tapped rather than trust an older one.

If the sale was made with a trade key that has since been removed, or the switch is now off, the record may never settle.
The way out is the same, and Cash out then says what needs turning on.

## The switch

Each phone is its own device on the web's **Agents** page, with **Can cash out** off to begin with. The phone can't turn
it on. While it's off, Cash out opens to "Cash out is off for this iPhone", with **Turn on**.
The server checks the switch on every call, so turning it off stops the phone at once. A Kalshi trade key is still
needed, connected on the same page.

This depends on PR 116, which lists iPhones beside Macs on that page and tells the app its scopes in `/viewer`.

## Testing, without real money

- **A stand-in for Kalshi** on this machine: a small local server with invented markets, bids, makers and fills. The
  sandbox's copy of the Worker is pointed at it, and that sandbox refuses every connection that isn't local. The keys
  are made up, so they'd be useless on Kalshi.
- **What it plays out:** filled, partly filled, unfilled, refused; the price moving 1¢, 3¢ and 6¢; no maker, a maker who
  withdraws, a worse requote; no reply before and after the order is placed; Kalshi down; the switch turned off mid-sale.
- **Stopping the app** at every row of the table above in the simulator, then checking the stand-in's own list: **never
  more than one order for one hold.** The same with the connection cut at each step.
- **A sale that never settles:** the stand-in keeps an order unanswered for good. The phone stays locked through 14
  minutes and a restart, unlocks only on the hold, and with half a position sold shows the lower count. Run for a single
  and a Combo.
- **Unit tests** for the phone's saved sale and its timings, beside the Mac's existing ones.

## Keeping it out of builds

- It's behind a `cash-out` build feature, off by default. While it waits for approval, the code also refuses to sell
  unless the server is on this machine.
- `ios/device.sh` and `ios/testflight.sh` refuse to build with it on.
- `ios/check-app.sh` fails if the calls that sell are in the app. It checks this from build 3's read-only part on.

After approval, the first real sale should be yours: one contract, on a phone you've switched on.

## To decide

1. **Locking a Prediction until its sale settles**, or until the Viewer unlocks it after 15 minutes. The web lets the
   Viewer try again after "Couldn't confirm" at 5 minutes. I recommend the lock: the server normally settles it sooner.
2. **Face ID before the hold.** The web has no equivalent. I'd leave it out at first, since the switch is off by default
   and the hold matches the web. It can be added without changing the rest.
