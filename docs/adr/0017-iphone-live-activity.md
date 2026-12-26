# The iPhone app's Live Activity, started by the server

_Supersedes ADR 0015 for the iPhone app. Hark stays gone._

ADR 0015 removed a Live Activity driven through someone else's webhook for one person. Sportsline now has its own iPhone app and its own APNs key (ADR 0016), so the server can start and update a card itself, for anyone.

## Decision

**One card a phone, by itself.** Apple's push-to-start opens it when a Game that matters goes live: one with an open Prediction of the Viewer's, a Starter of their own, or a Team they follow. It holds up to four Games in an order that doesn't jump, and ends when none are left. There's nothing to pin.

**A card is up only when the phone says so.** Apple accepting a start proves nothing: the phone may be off, or iOS may be waiting for the person to allow the first one. Each start names an id, and only that card's update token coming back confirms it. Until then Alerts arrive as they always have.

**An Alert or the card, never both by design.** An Alert for a phone with cards goes to its `LiveCard`, which lights the card if it's confirmed, shows that Game and Apple takes the push, and otherwise sends the ordinary Alert. It keeps each Alert's id, so asking twice sends once. When the truth can't be known (Apple or the `LiveCard` didn't answer), the Alert is sent: a double is better than silence. Browsers' Alerts never come this way.

**One owner.** A `LiveCard` Durable Object per Viewer is the only thing that starts, updates or ends cards, so several LiveGames feed one card without racing, and `timestamp`, by which Apple orders updates, only goes up. LiveGames tell it when a shown fact changes, at most about once a minute for a clock alone, without holding up a poll. It works from its alarm and holds no timers.

**A start is never retried in a loop.** At most 4 a day a phone, 30 minutes apart. One that isn't answered in 3 minutes is given up on, and its Games stay with Alerts; two in a row stop starts until the app is heard from. Only a clear refusal is tried once more. A card swiped away isn't started again for the Games it held. Installing an app update takes the card down as well, and the new build then reports it as if swiped. So a card reported gone by a build that never sent its token counts as lost, and its Games may have one more start, once, within the same limits.

**Asked for, the app puts it up.** A tap in the open app brings the card back (`show`), past any swipe or limit. The server makes the card and its id, and sends no start, so nothing can arrive twice: it replaces whatever card was on record, and an earlier start still on its way has its token refused. The same proof holds: Alerts until the token comes. Ten an hour, so a stuck app can't loop.

**Renewal.** iOS ends a card at 8 hours. From 7 h 15 min the next moment is sent as a new card's start, since every start must alert; at 7 h 45 min it's renewed anyway. The old card stays until the new one's token arrives, and a moment whose new card hasn't answered in a minute goes to the old card too.

**Priority 10 is for scores and moments.** Apple limits it without saying how far. We stop at 40 an hour, 15 where the person has turned frequent updates off, and scores fall to priority 5 at half that. Basketball scores and clocks are always 5.

**No amounts of money** on the card or in its alert: a Lock Screen is read by whoever is near.

**Off is a table, not a deploy.** `live_activity_switch` holds the Viewers it's on for, or `*` for everyone. No row is off, and so is a table that can't be read. Taking the row away ends the cards and returns every phone to Alerts.

**Two deploys.** Cloudflare won't roll a Worker back past a deploy that adds a Durable Object class. The empty class and its tables went out first, so this can be rolled back.

## Consequences

- A phone needs its Alerts on to have a card: they're the fallback.
- After a card is swiped away, a moment can still be sent to it until Apple refuses its token or the app reports it. Apple doesn't document when that is. `LiveCard` logs enough to measure it, and `afterLit` marks where a silent check would go.
- An iPhone that also gets Sportsline's web Alerts gets those as before.
- Switching it off ends the cards at each `LiveCard`'s next push or alarm, within 10 minutes. Alerts are back within half a minute.
