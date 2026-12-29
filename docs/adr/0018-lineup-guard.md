# Lineup guard: a Starter who's out, before the lock

A Starter ruled out an hour before the Game scores nothing unless the Viewer happens to look. The iPhone's Quick lineup already picks the best Lineup (ADR 0010, "Lineups"). Lineup guard notices, says so once, and opens it filled in.

## Decision

**It only looks.** The server never changes a Lineup. The Alert opens Quick lineup, which reads ESPN again, and the Viewer sets it.

**It rides on the sync.** Each sync already reads the Viewer's roster with injuries and slots (and ESPN's locks), so the check asks a league's provider for nothing more. Only when an unlocked Starter is out does it read ESPN's public schedule, which is cached for an hour. Our own Games then take out any that are postponed.

**Out means won't play.** `OUT`, `SUSPENSION`, `INJURY_RESERVE`, and baseball's injured lists, paternity and bereavement. Doubtful, questionable, day-to-day and any status we don't know are not out. They must have a Game to come today (this week in football) with a time, and not be locked by ESPN's word.

**The same choice as Quick lineup.** `src/lib/fantasy/best.ts` is the iPhone's `best.rs`, and both are tested against `native/tests/fixtures/lineup-best.json` (`bun scripts/lineup-best-cases.ts`).

**The time is the first lock of anyone who'd move.** Moves are made together, so one lock spoils them all. With no one on the bench, it's when an add stops counting: the day's first Game by the day, the Starter's own in football. If an add would already land tomorrow, there's nothing to do and nothing is said.

**One Alert, in the last two hours.** At once if the news comes later than that, never in the last minute or after. It's sent again only for someone else out, the replacement it named going out, or a replacement where there was none; at most four a league a period. If the Starter is cleared or already replaced, the same Alert is quietly put right. It uses Fantasy's Alert level: off sends none.

**Old data says nothing.** A sync that fails, or can't read the schedule, sends nothing. What was found is shown for 10 minutes and never past the lock. While a Lineup change is being made here, nothing is sent.

**Only the Viewer's `ViewerSync` sends,** so two never do at once. What was found and what was said are one row a league in `lineup_guards`, written only once there's been something.

**A table turns the Alerts on.** `lineup_alert_switch` holds the Viewers they're on for, or `*` for everyone. No row is off, and so is a table that can't be read, so stopping them needs no deploy. The app still shows who's out.

**Head-to-head leagues, on ESPN and Sleeper.** Sleeper's Players lock as their own Game starts, and which slots they fit comes from their position. With ESPN's roster moves off, or on Sleeper, the Viewer is told the same, but there's no Set lineup here. Season-long leagues stay quiet: Quick lineup isn't for them.

**Quick lineup is on the web too,** for now's period only. It reads ESPN as it opens, picks with `best.ts`, and sends only on Set lineup, through the same change the iPhone makes. After no answer, trying again sends the same id, so it's never made twice.

## Consequences

- A sync is every 2 minutes, 30 seconds while a Matchup is live, so news is told that much late, on top of ESPN's own delay.
- An iPhone reports its time zone with its push token. One that hasn't gets Eastern, marked "ET".
- Rolling back is safe: the table and column are only added.
