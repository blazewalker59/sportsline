# Viewers make ESPN roster moves from Sportsline, one confirmed tap at a time

_Amended by ADR 0013 ("Actions from native"): a Mac app the Viewer has allowed roster moves can make the same moves over `/api/v1`, through the same code and checks._

_Amended December 2026: a move says when it lands, and a drop alone is sent as ESPN's own site sends it ("Landing")._

_Amended December 2026: a Viewer can also set their Lineup, under the same opt-in ("Lineups")._

The league page lists each Fantasy league's Available players (CONTEXT.md). Viewers want to act on what they find there: pick up a free agent, put in a waiver claim, drop someone to make room. Until now ESPN connections were read-only by Sportsline's choice (docs/adr/0004), not ESPN's: the stored `SWID` and `espn_s2` cookies are the Viewer's full ESPN session and could always make moves. This changes that choice for roster moves only. It doesn't change what's stored or how it's sealed.

**The moves.** In an ESPN league, a Viewer can, for their own team only:
- **add** a free agent, dropping one of their Players or not;
- **claim** a Player on waivers, with a drop or not, and a bid where the league uses a budget (FAAB);
- **drop** a Player.

Out of scope: trades, cancelling or reordering waiver claims (done on ESPN), and anything a league manager does for another team. Sleeper leagues stay look-only, since Sleeper has no API for moves.

**Opting in.** Moves are off until the Viewer turns them on for their ESPN connection. The setting says what it allows: "Add, drop and claim players, and set your lineup, from Sportsline." Turning it on grants nothing new (the cookies already allow it), but a Viewer who connected for reading never finds Sportsline acting on ESPN unexpectedly. Disconnecting ESPN turns it off.

**Only the Viewer, only on a tap.** A move is made only by the Viewer's own request from the league page, in a server function behind their session. The Scheduler, ViewerSync and background syncs never make one, and Agents (docs/adr/0007) get no tool for it. If Agents ever propose moves, they'll follow docs/adr/0008: a proposal the Viewer approves.

**Confirming.** Tapping Add, Claim or Drop on a Player opens a sheet:
- the Player, and who to drop from the Viewer's roster (optional unless ESPN says the roster is full);
- the bid, in a budget league, with what's left of the budget;
- a summary in words ("Add Keegan Murray, drop Jordan Clarkson") and one Confirm button.

Nothing is sent before Confirm.

**Sending.** On Confirm, Sportsline:
1. Re-reads the league from ESPN, checking that the Player is still a free agent (or on waivers, for a claim) and that the Player to drop is still on the Viewer's team. If either has changed, it stops and says so.
2. Records the move under an id the page made when the sheet opened. A second Confirm for the same id (a double tap, a resend) finds it recorded and sends nothing.
3. Sends it once to ESPN's transactions endpoint (`POST lm-api-writes.fantasy.espn.com/apis/v3/games/{sport}/seasons/{season}/segments/0/leagues/{league}/transactions/`). The body gives the move's type (`FREEAGENT` for an add, with a drop or not; `WAIVER` for a claim; `ROSTER` for a drop alone), the Viewer's team and member id, the current scoring period, a claim's bid, and each Player added or dropped.
4. Never retries automatically, since a lost reply might mean the move went through.

ESPN enforces the league's own rules: roster limits, positions, Players whose Game has started, acquisition limits. Sportsline doesn't copy them; when ESPN refuses, its reason is shown.

**Outcomes.** Every move is kept with its result:
- **done:** an add or drop ESPN carried out;
- **pending:** a claim ESPN accepted, to be decided when the league's waivers run;
- **lost:** a claim another team won;
- **refused:** ESPN said no (a 4xx), with its reason; nothing changed;
- **unknown:** sent, but no answer came back (no reply, a timeout, a 5xx), so it may have gone through.

An unknown move is looked up at the league's next syncs, in the rosters they read: an add or drop is done once ESPN's rosters show it, and refused if they still don't after 15 minutes. A claim with no answer is taken as pending, since it may be waiting for waivers. A pending claim is followed the same way until it's won (done) or lost. A move still sending after 2 minutes lost its Worker and is treated as unknown. The Activity tab already shows what happened on ESPN, so a Viewer can always check there.

**Landing.** In basketball and baseball, an add or drop made after the day's first scheduled Game (anyone's) lands the next day; in football it lands now. That's ESPN's rule ("Lineup and Roster Lock Times", ESPN Fan Support), and ESPN gives the scoring period a move made now lands in as `status.transactionScoringPeriod`, so Sportsline reads it rather than working it out from the clock.
- The sheet says when the move takes effect ("Takes effect today", "Takes effect Saturday, December 26"), and sends back the day it showed. If that has changed by the time it's sent (a Game started, the day turned over), nothing is sent and the new day comes back to confirm. A client that sends none isn't checked.
- The day is kept on the move. A claim has none: it lands when waivers run, if it wins.
- The checks before sending, and settling an unknown add or drop, read the rosters of the day it lands: today's never show it.

**Lineups.** A Viewer can also move their own Players between starting places, the bench and IR, for today or a later day (`/api/v1/fantasy/{leagueId}/lineup`). The opt-in, the `roster` scope and "only on a tap" are the same. Viewers who opted in before Lineups stay opted in; the setting, and each device's switch, now say it.
- **Read fresh.** The Lineup is read from ESPN for the day on screen each time, and never stored.
- **Locks are ESPN's.** A Player is locked when ESPN says so (`lineupLocked`), and then can't be moved at all that day. The schedule only says when that's due.
- **One change.** A swap or a chain is one set of slot moves, made by ESPN together or not at all. It has an id from the app, is kept in `lineup_changes`, and is sent once: `ROSTER` for the current scoring period, `FUTURE_ROSTER` for a later one. A move to or from IR is always `ROSTER` for the current one, and ESPN lands it itself, as it does a drop: sent as a future one it's refused ("BE moves not allowed for future lineup transactions."). Once IR moves land later than today, one goes on its own, not with other moves. A league has one on its way at a time, held by a unique index.
- **When it lands.** On the day it's for, except that a change to or from IR lands when an add or drop would. A change for the day on screen is sent by the tap that finishes it, with no further question, since it can be moved back; one that lands on another day is confirmed first, with that day shown. If the day is no longer true, nothing is sent and the new one comes back.
- **Checked just before sending,** against the roster of the day it lands: that it's the lineup they were shown, nobody is locked, everyone may play where they're going, and there's room. ESPN still has the last word.
- **Only their own team,** by ESPN's list of owners alone. A league manager's session could change anyone's, so there's no falling back to the team kept for the league.
- **No answer.** The roster of the day it lands is read again when the change or that Lineup is next looked at: done if every move shows, refused if none does after 2 minutes, and still unknown if the lineup has changed some other way.
- At most 60 changes an hour, since setting a Lineup takes several.

**Limits.** One move at a time per league, and at most 10 moves per Viewer per hour, so a bug or a stuck button can't churn a roster.

## Considered Options

- **Stay read-only and link out to ESPN.** The safest option, and nothing can go wrong in Sportsline. But the Viewer has to find the Player again in ESPN's app, which is what the Players tab was meant to save.
- **Moves on by default.** Simpler, but a Viewer who connected only to read would discover Sportsline could change their roster. Opting in costs one toggle.
- **Let Agents make moves within limits.** "Pick up the best streamer" is a natural ask. But a drop can't be undone: the dropped Player goes to waivers, where anyone can claim them. Moves stay with the Viewer; proposals could come later.
- **Retry a move with no answer.** It would get more moves through on a bad connection, but could make the same claim twice or drop a Player who'd already been replaced. Recording it as unknown and checking costs a few minutes.

## Consequences

- ADR 0004's "nothing it does changes a lineup or roster" no longer holds for Viewers who opt in. Everything else in 0004 stands. A leak of the database and the Worker secret was already a leak of sessions that could make moves; that risk is unchanged.
- The endpoint is ESPN's own and undocumented. If ESPN changes or blocks it, moves fail as refused or unknown, and the Players tab goes back to look-only until it's fixed. Reading isn't affected.
- A wrong drop can't be taken back from Sportsline, only reclaimed through waivers like any other Player. The fresh check and the Confirm sheet are the guard.
- Moves serve every Viewer with an ESPN connection, with no extra setup. Sleeper Viewers keep the Players tab without moves.
