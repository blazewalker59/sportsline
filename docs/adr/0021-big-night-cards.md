# Big night cards, from a bar set on past seasons

When an Available player is having a night far past their normal, the Viewer should be able to get there first. A card that's wrong most nights would be ignored, so the bar matters more than the card.

## Decision

**The bar is measured, not guessed.** Every number is in `BARS` (src/lib/fantasy/bigNight.ts), set by replaying play-by-play as it happened: tuned on one season, then checked on dates it wasn't tuned on. Football and basketball held up, at about two cards a week in each league. Baseball's cards were no better than picking a similar Player, so it has none. What a Player has done is compared with a normal full game (football: the week's projection), never projected.

**Two steps, so ESPN is asked about few.** After each of a Viewer's ESPN syncs (every 30 seconds while a Game is live), the box scores already stored say whose line could clear the bar. Only those Players, and Players on a card still up, are asked about in each league: one read, with `filterIds`. ESPN's answer gives their status there, tonight in the league's own points, and their normal. The floor stays in ESPN's default points, which the bar was measured in; the ratio is in the league's own.

**ESPN's word, or no card.** A Player on any team there, bench and IR included, never shows. A card not confirmed for ten minutes isn't shown until it is. Confirming a Roster move reads the rosters again, as every move does (0010), and nothing is sent without that tap.

**Few.** One card a Player a night, in the first of the Viewer's leagues where they're available, and three a night. Up until noon Eastern the next day. Dismissing one hides that Player in that league for a week. Only in ESPN leagues with Roster moves on: anywhere else there's nothing to do about it.

**No Alert.** Each card keeps what an Alert would have said and when (`fantasy_big_nights.alert`), to judge the bar by before any is sent.

**Off quickly.** `BIG_NIGHT_SPORTS` (wrangler.jsonc) lists the sports that are on. Emptying it stops the checks and hides every card, on every client, with no release.

## Consequences

- Cards come late: usually in the fourth quarter.
- It finds what others will pick up, not who has changed. Next games go back to about normal.
- Our football box scores leave out fumbles lost, so the floor can be two points generous.
- ESPN's limits on adds aren't read; its refusal is shown.
