/**
 * The days a Matchup's Games are on (pure, for the server and the sheet
 * alike). Football's window is the NFL week, Tuesday to Monday (Eastern),
 * as ESPN's matchup is; basketball's and baseball's scoring is daily, so
 * today and a few days ahead.
 */

import type { GameSummary } from '@/lib/model/timeline'
import type { League } from '@/lib/model/types'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'

/** Days of the window: football's NFL week, else today and a few ahead. */
export function matchupWindow(
  league: League,
  today: string,
): { from: string; to: string } {
  if (league === 'nfl') {
    // Sports Days are calendar days; the week turns over on Tuesday.
    const weekday = new Date(`${today}T12:00:00Z`).getUTCDay()
    const sinceTuesday = (weekday + 5) % 7
    const from = shiftSportsDay(today, -sinceTuesday)
    return { from, to: shiftSportsDay(from, 6) }
  }
  return { from: today, to: shiftSportsDay(today, 4) }
}

/**
 * A Game belongs to this window when its Sports Day does, or when the
 * kickoff's Sports Day does. Monday night is 00:15 UTC Tuesday; a row
 * stored on that UTC date still counts. A Tuesday afternoon game does not.
 */
export function countsInMatchupWindow(
  game: { sportsDay: string; startsAt: string },
  window: { from: string; to: string },
): boolean {
  if (game.sportsDay >= window.from && game.sportsDay <= window.to) return true
  const day = sportsDayOf(new Date(game.startsAt))
  return day >= window.from && day <= window.to
}

/**
 * The Games among these that can be a Lineup's now: the League's, in the
 * Matchup's window around today. A Timeline showing a past Sports Day hands
 * over that day's Games; a Team's Final from last week is not its Game
 * this week (nor is it in play).
 */
export function currentMatchupGames(
  league: League,
  games: ReadonlyArray<GameSummary>,
  now: Date = new Date(),
): Array<GameSummary> {
  const window = matchupWindow(league, sportsDayOf(now))
  return games.filter(
    (g) => g.league === league && countsInMatchupWindow(g, window),
  )
}
