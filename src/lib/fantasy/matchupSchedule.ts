/**
 * The pro Games on each day of a Matchup, whoever plays in them, from ESPN
 * Fantasy's own pro schedule: it has the whole season, where `games` holds
 * only the days already synced. Each Game is under the scoring period ESPN
 * counts it in, so one that ends after midnight is still that night's. A
 * basketball category league's Players come with their season averages, to
 * stand where a day still to come has no stats. Pure.
 */

import { spanStats } from './freeAgents'
import { periodDay } from './proSchedule'
import type { z } from 'zod'
import type { matchupScheduleSchema } from '@/lib/api/schemasExtras'
import type { LeagueCategory } from './categories'
import type { WireSeasonStat } from './freeAgents'
import type { MatchupView, WireLeague } from './matchup'
import type { WireProSchedule } from './proSchedule'
import type { FantasySport } from './sports'

export type MatchupSchedule = z.output<typeof matchupScheduleSchema>
type Day = MatchupSchedule['days'][number]

/** The scoring periods of a Matchup: a category league's days, or the one it's in (football's week). */
export function matchupPeriods(
  m: Pick<MatchupView, 'days' | 'scoringPeriod' | 'matchupPeriod'>,
): Array<number> {
  const now = m.scoringPeriod ?? m.matchupPeriod
  return [...new Set([...(m.days ?? []), now])].sort((a, b) => a - b)
}

/** Each of these scoring periods' Games, soonest first. */
export function scheduleDays(
  sport: FantasySport,
  wire: WireProSchedule,
  periods: ReadonlyArray<number>,
): Array<Day> {
  const teams = wire.settings?.proTeams ?? []
  return periods.map((scoringPeriod) => {
    // Both Teams list the Game.
    const games = new Map<number, Day['games'][number]>()
    for (const t of teams)
      for (const g of t.proGamesByScoringPeriod?.[scoringPeriod] ?? [])
        if (g.id !== undefined && g.date && g.homeProTeamId && g.awayProTeamId)
          games.set(g.id, {
            id: String(g.id),
            startsAt: new Date(g.date).toISOString(),
            tbd: g.startTimeTBD === true,
            away: g.awayProTeamId,
            home: g.homeProTeamId,
          })
    return {
      scoringPeriod,
      // A football week is several days.
      sportsDay: sport === 'football' ? null : periodDay(wire, scoringPeriod),
      games: [...games.values()].sort(
        (a, b) =>
          a.startsAt.localeCompare(b.startsAt) || a.id.localeCompare(b.id),
      ),
    }
  })
}

/**
 * Every rostered Player's season averages by ESPN's player id, with the
 * parts of a rate (makes and attempts) beside it. Basketball only: a
 * baseball season is kept as totals, and a pitcher's average day isn't one.
 */
export function rosterAverages(
  sport: FantasySport,
  season: number,
  league: WireLeague,
  categories: ReadonlyArray<LeagueCategory> | null,
): MatchupSchedule['averages'] {
  if (sport !== 'basketball' || !categories) return null
  const out: NonNullable<MatchupSchedule['averages']> = {}
  for (const t of league.teams ?? [])
    for (const e of t.roster?.entries ?? []) {
      const p = e.playerPoolEntry?.player
      const id = p?.id ?? e.playerId
      const line = (p?.stats as Array<WireSeasonStat> | undefined)?.find(
        (l) =>
          (l.statSourceId ?? 0) === 0 &&
          l.statSplitTypeId === 0 &&
          l.seasonId === season,
      )
      const stats = spanStats(sport, line, categories)?.stats
      if (id !== undefined && stats) out[String(id)] = stats
    }
  return out
}
