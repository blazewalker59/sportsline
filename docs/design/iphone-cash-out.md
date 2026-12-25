# Cash out on the iPhone

**Status: proposed. No screen for it is written, and no build that can be installed contains it.**

It sells through the same `/api/v1` calls and server checks as the Mac app (docs/adr/0012, docs/api-v1.md). What's
new is on the phone's side: iOS can stop the app in the middle of a sale, so the sale has to outlive the app.

## What the Viewer does

1. **Cash out**, beside Open in Kalshi, on an open Prediction. It opens a sheet and asks for a price.
2. The sheet shows how many contracts (all, half, or a number), the price, Kalshi's fee, what they'd get, and for a
   single the worst price it could sell at. A Combo waits for a market maker's price.
3. **Hold to confirm**, 0.9 seconds, with a ring that fills. Letting go early does nothing. VoiceOver asks once more instead.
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
the cash out's record after 1, 2, 4 and 8 seconds, then every 15, for 5 minutes, as the web does. After that: "We
couldn't confirm this sale with Kalshi, so it may have gone through. Check Kalshi before you try again."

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
  start on this phone until the record settles.
- **Leaving a Combo's sheet** closes its request. If iOS stops the app first, the request ends by itself in 5 minutes,
  and nothing can sell without a hold.
- **Signing out** with a sale unsettled says so first, then deletes the file. The server still settles it.

| Stopped… | On return |
|---|---|
| Before the file is saved | Nothing was sent |
| Saved, but never sent | No record: "Nothing was sold", 2 minutes after |
| Sent, answer lost | The record says: sold, partly, not sold, or still checking |
| After the answer, before it was shown | The same record, shown once |

## The switch

Each phone is its own device on the web's **Agents** page, with **Can cash out** off to begin with. The phone can't turn
it on. While it's off, Cash out opens to "Turn on 'Can cash out' for this iPhone on the web's Agents page", with a link.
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
- **Unit tests** for the phone's saved sale and its timings, beside the Mac's existing ones.

## Keeping it out of builds

- It's behind a `cash-out` build feature, off by default. While it waits for approval, the code also refuses to sell
  unless the server is on this machine.
- `ios/device.sh` and `ios/testflight.sh` refuse to build with it on.
- `ios/check-app.sh` fails if the calls that sell are in the app. It checks this from build 3's read-only part on.

After approval, the first real sale should be yours: one contract, on a phone you've switched on.

## To decide

1. **Locking a Prediction until its sale settles.** The web lets the Viewer try again after "Couldn't confirm". I
   recommend that the phone doesn't: the server normally settles it within minutes, and Open in Kalshi stays available.
2. **Face ID before the hold.** The web has no equivalent. I'd leave it out at first, since the switch is off by default
   and the hold matches the web. It can be added without changing the rest.
