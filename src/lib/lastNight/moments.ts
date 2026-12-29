/**
 * The play that settled a Leg: the one after which it stood as it ended,
 * from the scores alone. A Leg that rests on anything else (a Player's
 * count, one half) has none, and neither does one that never turned. Pure.
 */

import type { LegView } from '@/lib/kalshi/read'
import { SPREAD, TOTAL, WINNER, WINS, cleanTitle } from '@/lib/kalshi/legTitle'

export interface Score {
  awayScore: number
  homeScore: number
}

type Leg = Pick<
  LegView,
  'title' | 'side' | 'status' | 'teamId' | 'eventTicker' | 'game'
>

/** Whether the Leg goes the Viewer's way at a score, or null: not by score. */
export function heldAt(leg: Leg): ((s: Score) => boolean) | null {
  const g = leg.game
  // A whole Game's winner, spread or total; "KXNBA1HSPREAD" is a half's.
  if (!g || !/^KX[A-Z]+(?:GAME|SPREAD|TOTAL)-/.test(leg.eventTicker ?? ''))
    return null
  const mine =
    leg.teamId === g.awayTeam.id
      ? 'awayScore'
      : leg.teamId === g.homeTeam.id
        ? 'homeScore'
        : null
  const margin = (s: Score) =>
    mine === null ? 0 : 2 * s[mine] - s.awayScore - s.homeScore
  const title = cleanTitle(leg.title)
  const no = leg.side === 'no'
  const spread = SPREAD.exec(title)
  if (spread) return mine && ((s) => margin(s) > Number(spread[2]) !== no)
  if (WINS.test(title) || WINNER.test(title))
    return mine && ((s) => margin(s) > 0 !== no)
  const total = TOTAL.exec(title)
  if (!total) return null
  const line = Number.parseFloat(total[2])
  if (total[1] === '') return (s) => s.awayScore + s.homeScore > line !== no
  return mine && ((s) => s[mine] > line !== no)
}

/** `plays`: every score of its Game, in order. */
export function decidingPlay<T extends Score>(
  leg: Leg,
  plays: ReadonlyArray<T>,
): T | null {
  const held = heldAt(leg)
  const g = leg.game
  const last = plays.at(-1)
  if (!held || g?.status !== 'final' || !last) return null
  // Missing its last scores, or settled another way: not certain.
  if (last.awayScore !== g.score.away || last.homeScore !== g.score.home)
    return null
  const ended = held(last)
  if (leg.status !== (ended ? 'won' : 'lost')) return null
  let at = plays.length - 1
  while (at > 0 && held(plays[at - 1]) === ended) at--
  if (at === 0 && held({ awayScore: 0, homeScore: 0 }) === ended) return null
  return plays[at]
}
