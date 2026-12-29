/**
 * Each pro Team's next Game, read from ESPN Fantasy's public pro schedule
 * (`proTeamSchedules_wl`), keyed by ESPN's pro team id: what Available
 * players shows beside each Player. Pure.
 */

import type { z } from 'zod'
import type { nextGameSchema, upcomingGameSchema } from '@/lib/api/schemas'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'

/** A Player's Team's next Game, as a row shows it. */
export type NextGame = z.output<typeof nextGameSchema>

/** One of the Games after it, with the scoring period it's in. */
export type UpcomingGame = z.output<typeof upcomingGameSchema>

/** One of ESPN's pro Games. */
export interface WireProGame {
  id?: number
  date?: number
  homeProTeamId?: number
  awayProTeamId?: number
  startTimeTBD?: boolean
  /** False for a Game put off (its makeup is another Game) or with no time set. */
  validForLocking?: boolean
}

/** One of ESPN's pro Teams, with its season's Games by scoring period. */
export interface WireProTeam {
  id?: number
  abbrev?: string
  proGamesByScoringPeriod?: Record<string, Array<WireProGame>>
}

export interface WireProSchedule {
  settings?: { proTeams?: Array<WireProTeam> }
}

/**
 * A Game that started this long ago still counts as the next one: it may
 * still be on.
 */
export const IN_PROGRESS_MS = 4 * 60 * 60_000

/**
 * The day a daily sport's scoring period is: ESPN numbers a season's days
 * in a row, so it's counted from the nearest one with a Game. Null when
 * the schedule has none.
 */
export function periodDay(
  wire: WireProSchedule,
  period: number,
): string | null {
  let best: { period: number; date: number } | null = null
  for (const t of wire.settings?.proTeams ?? [])
    for (const [key, games] of Object.entries(t.proGamesByScoringPeriod ?? {}))
      for (const g of games)
        if (
          g.date !== undefined &&
          (!best ||
            Math.abs(Number(key) - period) < Math.abs(best.period - period))
        )
          best = { period: Number(key), date: g.date }
  return (
    best &&
    shiftSportsDay(sportsDayOf(new Date(best.date)), period - best.period)
  )
}

/** How many Games to come each Player carries. */
export const UPCOMING_GAMES = 4

const abbrevsOf = (wire: WireProSchedule): Map<number, string> =>
  new Map(
    (wire.settings?.proTeams ?? []).flatMap((t) =>
      t.id === undefined || !t.abbrev ? [] : [[t.id, t.abbrev] as const],
    ),
  )

/** A Game as one of its Teams' rows shows it. */
function gameFor(
  teamId: number,
  g: WireProGame,
  abbrevs: Map<number, string>,
): NextGame {
  const home = g.homeProTeamId === teamId
  const other = home ? g.awayProTeamId : g.homeProTeamId
  return {
    startsAt: g.date!,
    opponent: (other !== undefined && abbrevs.get(other)) || null,
    home,
    tbd: g.startTimeTBD === true,
  }
}

/** Each pro Team's next Game from `now`, by ESPN pro team id. */
export function nextGames(
  wire: WireProSchedule,
  now: number,
): Map<number, NextGame> {
  const abbrevs = abbrevsOf(wire)
  const out = new Map<number, NextGame>()
  for (const t of wire.settings?.proTeams ?? []) {
    if (t.id === undefined || t.id === 0) continue
    let best: WireProGame | null = null
    for (const games of Object.values(t.proGamesByScoringPeriod ?? {}))
      for (const g of games) {
        if (g.date === undefined || g.date < now - IN_PROGRESS_MS) continue
        if (!best || g.date < best.date!) best = g
      }
    if (best) out.set(t.id, gameFor(t.id, best, abbrevs))
  }
  return out
}

/**
 * Each pro Team's next few Games that haven't started, soonest first, by
 * ESPN pro team id: empty for a Team with none left. A doubleheader is two
 * Games in one period and a bye a period without one. A Game put off keeps
 * its old entry, which can't lock any more, beside its makeup's.
 */
export function upcomingGames(
  wire: WireProSchedule,
  now: number,
): Map<number, Array<UpcomingGame>> {
  const abbrevs = abbrevsOf(wire)
  const out = new Map<number, Array<UpcomingGame>>()
  for (const t of wire.settings?.proTeams ?? []) {
    const id = t.id
    if (id === undefined || id === 0) continue
    const games = Object.entries(t.proGamesByScoringPeriod ?? {}).flatMap(
      ([period, all]) =>
        all.flatMap((g) => {
          if (g.date === undefined || g.date <= now) return []
          if (g.validForLocking === false && !g.startTimeTBD) return []
          return [{ ...gameFor(id, g, abbrevs), period: Number(period) }]
        }),
    )
    games.sort((a, b) => a.startsAt - b.startsAt)
    out.set(id, games.slice(0, UPCOMING_GAMES))
  }
  return out
}
