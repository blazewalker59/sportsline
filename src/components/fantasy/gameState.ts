/**
 * A Lineup Player's Game, from the Games we have: when it is, and whether
 * they're in the action (football: their unit on the field; basketball:
 * on the court). Pure.
 */

import { daySportsDay } from './format'
import type { LineupPlayer, MatchupView } from '@/lib/fantasy/matchup'
import type { GameSummary } from '@/lib/model/timeline'
import { currentMatchupGames } from '@/lib/fantasy/matchupWindow'
import { SPORTS } from '@/lib/fantasy/sports'
import { weekdayTime } from '@/lib/time/format'

/**
 * The Games a Matchup's Lineups show for one of its days (`scoringPeriod`;
 * null: the summary, which shows none). Football's current week: each
 * Team's Game this NFL week, whichever Sports Day the Games were read
 * for, so a Final from last week (a Timeline on a past day hands those
 * over) never stands in for this week's. Elsewhere only that day's, so a
 * Player off that day shows no Game rather than their next one.
 */
export function lineupGames(
  m: Pick<MatchupView, 'sport' | 'scoringPeriod'>,
  scoringPeriod: number | null,
  games: ReadonlyArray<GameSummary>,
  now: Date = new Date(),
): Array<GameSummary> {
  if (scoringPeriod === null) return []
  const league = SPORTS[m.sport].league
  if (m.sport === 'football' && scoringPeriod === m.scoringPeriod)
    return currentMatchupGames(league, games, now)
  const sportsDay = daySportsDay(m, scoringPeriod, now)
  return games.filter((g) => g.league === league && g.sportsDay === sportsDay)
}

/**
 * Games whose reading may be old (the connection is down, a poll failed):
 * who was on the court may have sat down since, so nobody is said to be.
 */
export function withoutCourt(
  games: ReadonlyArray<GameSummary>,
): Array<GameSummary> {
  return games.map((g) => {
    const detail = g.situation?.detail
    return g.situation && detail && 'onCourt' in detail
      ? {
          ...g,
          situation: { ...g.situation, detail: { ...detail, onCourt: [] } },
        }
      : g
  })
}

export interface GameState {
  game: GameSummary
  home: boolean
  /** "Sun 4:25 PM", "Q2 0:03", "Final". */
  status: string
  live: boolean
  upcoming: boolean
  /** Their unit on the field (football), or on the court (basketball). */
  onField: boolean
  redZone: boolean
}

/** The Player's own team in their Game (for its colors). */
export function stateTeam(state: GameState): GameSummary['awayTeam'] {
  return state.home ? state.game.homeTeam : state.game.awayTeam
}

/**
 * A Player's Game from the Games we have: its state; in football whether
 * their unit is on the field (their team has the ball, or for a defense,
 * doesn't) and in the red zone (inside the 20); in basketball whether
 * they're one of the five on the court.
 */
export function gameState(
  p: LineupPlayer,
  games: ReadonlyArray<GameSummary>,
  timeZone: string | null,
): GameState | null {
  const abbrev = p.teamAbbrev?.toUpperCase() ?? null
  const byAbbrev = (side: GameSummary['awayTeam']) =>
    abbrev !== null && side.abbreviation.toUpperCase() === abbrev
  const byId = p.teamId
    ? games.find(
        (x) => x.awayTeam.id === p.teamId || x.homeTeam.id === p.teamId,
      )
    : undefined
  const g =
    byId ??
    (abbrev
      ? games.find((x) => byAbbrev(x.awayTeam) || byAbbrev(x.homeTeam))
      : undefined)
  if (!g) return null
  const home = byId ? g.homeTeam.id === p.teamId : byAbbrev(g.homeTeam)
  const live = g.status === 'live' || g.status === 'delayed'
  const upcoming = !live && g.status !== 'final'
  const status = live
    ? (g.situation?.segmentLabel ?? 'Live')
    : g.status === 'final'
      ? 'Final'
      : weekdayTime(g.startsAt, timeZone)
  const base = { game: g, home, status, live, upcoming }
  const detail = (g.situation?.detail ?? {}) as {
    possession?: string | null
    downDistance?: string | null
    onCourt?: Array<string>
  }
  // Nobody plays in a delay.
  const playing = g.status === 'live'
  if (playing && g.league === 'nba') {
    const onCourt = Boolean(p.playerId && detail.onCourt?.includes(p.playerId))
    return { ...base, onField: onCourt, redZone: false }
  }
  if (!playing || g.league !== 'nfl' || !detail.possession)
    return { ...base, onField: false, redZone: false }
  const ours = home ? g.homeTeam.abbreviation : g.awayTeam.abbreviation
  const hasBall = detail.possession === (p.teamAbbrev ?? ours)
  const defense = p.positionId === 16
  const spot = /at ([A-Z]{2,4}) (\d{1,2})/.exec(detail.downDistance ?? '')
  // Inside the 20 on the defending team's side.
  const redZone =
    spot !== null && spot[1] !== detail.possession && Number(spot[2]) <= 20
  const onField = defense ? !hasBall : hasBall
  return { ...base, onField, redZone: onField && redZone }
}
