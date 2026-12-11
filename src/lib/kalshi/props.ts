/**
 * Where a stat prop stands: a Leg like "Miami (FL): 300+ receiving yards"
 * read against our live box score (212 of 300). Kalshi's series name says
 * which stat (…RECYDS, …PTS, …KS), the market's strike says the line, and
 * the box score (or the score itself, for totals) says where it's at. Pure.
 */

import type { z } from 'zod'
import type { progressSchema } from '@/lib/api/schemas'
import type { GameSummary } from '@/lib/model/timeline'
import type { GameBox, League, Side } from '@/lib/model/types'

export type Progress = z.output<typeof progressSchema>

/** A spread's lead in words: "Up 4", "Down 3", "Tied". */
export function marginText(lead: number): string {
  return lead > 0 ? `Up ${lead}` : lead < 0 ? `Down ${-lead}` : 'Tied'
}

/** How far along the meter is: 0 to 1 (a margin behind is 0). */
export function progressShare(p: Progress): number {
  return Math.min(1, Math.max(0, p.current) / Math.max(1, p.target))
}

interface Stat {
  /** Box table (by title suffix) and columns summed for the value. */
  table?: string
  columns?: ReadonlyArray<string>
  /** Another table's columns added in (touchdowns: rushing + receiving). */
  also?: { table: string; columns: ReadonlyArray<string> }
  /** Which figure of a "made/attempted" cell: 1 for attempts. */
  part?: 0 | 1
  /** Read the score instead: one team's, both, or the team's lead. */
  score?: 'team' | 'total' | 'margin'
  label: string
}

const FOOTBALL: Array<[RegExp, Stat]> = [
  [/RECYDS$/, { table: 'Receiving', columns: ['YDS'], label: 'rec yds' }],
  [/(RSH|RUSH)YDS$/, { table: 'Rushing', columns: ['YDS'], label: 'rush yds' }],
  [/PASSYDS$/, { table: 'Passing', columns: ['YDS'], label: 'pass yds' }],
  [/PASSTDS?$/, { table: 'Passing', columns: ['TD'], label: 'pass TD' }],
  [/(RSH|RUSH)TDS?$/, { table: 'Rushing', columns: ['TD'], label: 'rush TD' }],
  [/RECTDS?$/, { table: 'Receiving', columns: ['TD'], label: 'rec TD' }],
  [/REC(S|EPTIONS)?$/, { table: 'Receiving', columns: ['REC'], label: 'rec' }],
  [
    /^TDS?$/,
    {
      table: 'Rushing',
      columns: ['TD'],
      also: { table: 'Receiving', columns: ['TD'] },
      label: 'TD',
    },
  ],
  [
    /PASSATT$/,
    { table: 'Passing', columns: ['C/ATT'], part: 1, label: 'pass att' },
  ],
  [/(RSH|RUSH)ATT$/, { table: 'Rushing', columns: ['CAR'], label: 'rush att' }],
  [/PASSINTS?$/, { table: 'Passing', columns: ['INT'], label: 'INT' }],
  [/SPREAD$/, { score: 'margin', label: 'pts' }],
  [/TEAMTOTAL$/, { score: 'team', label: 'pts' }],
  [/^TOTAL$/, { score: 'total', label: 'pts' }],
]

const BASKETBALL: Array<[RegExp, Stat]> = [
  [/^PTS$/, { table: 'Players', columns: ['PTS'], label: 'pts' }],
  [/^REB$/, { table: 'Players', columns: ['REB'], label: 'reb' }],
  [/^AST$/, { table: 'Players', columns: ['AST'], label: 'ast' }],
  [/^3PT$/, { table: 'Players', columns: ['3PT'], label: '3PM' }],
  [/^BLK$/, { table: 'Players', columns: ['BLK'], label: 'blk' }],
  [/^STL$/, { table: 'Players', columns: ['STL'], label: 'stl' }],
  [
    /^PRA$/,
    { table: 'Players', columns: ['PTS', 'REB', 'AST'], label: 'P+R+A' },
  ],
  [/SPREAD$/, { score: 'margin', label: 'pts' }],
  [/TEAMTOTAL$/, { score: 'team', label: 'pts' }],
  [/^TOTAL$/, { score: 'total', label: 'pts' }],
]

const STATS: Record<League, Array<[RegExp, Stat]>> = {
  nfl: FOOTBALL,
  cfb: FOOTBALL,
  nba: BASKETBALL,
  cbb: BASKETBALL,
  mlb: [
    [/^HITS?$/, { table: 'Batting', columns: ['H'], label: 'hits' }],
    [
      /^HRR$/,
      { table: 'Batting', columns: ['H', 'R', 'RBI'], label: 'H+R+RBI' },
    ],
    [/^KS$/, { table: 'Pitching', columns: ['K'], label: 'K' }],
    [/SPREAD$/, { score: 'margin', label: 'runs' }],
    [/TEAMTOTAL$/, { score: 'team', label: 'runs' }],
    [/^TOTAL$/, { score: 'total', label: 'runs' }],
  ],
  nhl: [
    [/^GOALS?$/, { table: 'Skaters', columns: ['G'], label: 'goals' }],
    [/^PTS$/, { table: 'Skaters', columns: ['P'], label: 'pts' }],
    [/^AST$/, { table: 'Skaters', columns: ['A'], label: 'ast' }],
    [/^SAVES?$/, { table: 'Goalies', columns: ['SV-SA'], label: 'saves' }],
    [/SPREAD$/, { score: 'margin', label: 'goals' }],
    [/TEAMTOTAL$/, { score: 'team', label: 'goals' }],
    [/^TOTAL$/, { score: 'total', label: 'goals' }],
  ],
}

const SERIES_PREFIX: Record<League, RegExp> = {
  nfl: /^KXNFL/,
  cfb: /^KXNCAAF/,
  // Men's college basketball: KXNCAAMB…, and the older KXNCAAB….
  cbb: /^KXNCAAM?B/,
  nba: /^KXNBA/,
  mlb: /^KXMLB/,
  nhl: /^KXNHL/,
}

/** The stat a Kalshi series counts, if it's one we can follow. */
export function statOf(
  league: League,
  eventTicker: string,
): (Stat & { team: boolean }) | null {
  const series = eventTicker.split('-')[0]
  if (!SERIES_PREFIX[league].test(series)) return null
  // A "Protected" market (…PROT) counts the same stat as its plain one.
  const rest = series.replace(SERIES_PREFIX[league], '').replace(/PROT$/, '')
  // Partial-game markets (first half, quarters, periods) aren't followed.
  if (/^\d[HQP]/.test(rest)) return null
  const hit = STATS[league].find(([pattern]) => pattern.test(rest))
  return hit ? { ...hit[1], team: rest.includes('TEAM') } : null
}

/** The value that wins a "greater than" line: 299.5 → 300. */
export function targetOf(
  floorStrike: number | null,
  title: string,
): number | null {
  if (floorStrike !== null) return Math.floor(floorStrike) + 1
  const plus = title.match(/(\d+(?:\.\d+)?)\+/)
  if (plus) return Number(plus[1])
  // A spread: "wins by over 2.5 points" → 3.
  const over = title.match(/by over (\d+(?:\.\d+)?)/i)
  return over ? Math.floor(Number(over[1])) + 1 : null
}

/**
 * A box cell as a number: "141" → 141, "3-8" (made-attempted) → 3, or
 * with `part` 1 the attempts (8).
 */
function cell(value: string | number | undefined, part: 0 | 1 = 0): number {
  if (typeof value === 'number') return part === 0 ? value : 0
  if (!value) return 0
  const n = Number(value.split(/[-/]/)[part])
  return Number.isFinite(n) ? n : 0
}

export function progressOf(input: {
  league: League
  eventTicker: string
  title: string
  floorStrike: number | null
  game: {
    score: GameSummary['score']
    awayTeam: { id: string }
    homeTeam: { id: string }
  }
  box: GameBox | null
  teamId: string | null
  playerId: string | null
}): Progress | null {
  const stat = statOf(input.league, input.eventTicker)
  const target = targetOf(input.floorStrike, input.title)
  if (!stat || target === null) return null
  const side: Side | null =
    input.teamId === input.game.homeTeam.id
      ? 'home'
      : input.teamId === input.game.awayTeam.id
        ? 'away'
        : null
  if (stat.score) {
    const { away, home } = input.game.score
    if (stat.score === 'total')
      return { current: away + home, target, label: stat.label }
    if (!side) return null
    const own = input.game.score[side]
    if (stat.score === 'team')
      return { current: own, target, label: stat.label }
    return {
      current: own - (away + home - own),
      target,
      label: stat.label,
      margin: true,
    }
  }
  // A player's stat with no Player matched: their team's total would be
  // wrong, so there's no progress to show.
  if (!stat.team && !input.playerId) return null
  if (!input.box) return { current: 0, target, label: stat.label }
  const box = input.box
  // A Player the box score doesn't have at all (not in the Game, or the
  // wrong one matched): unknown, not 0. One in it with no row in this
  // stat's table (no catches yet) has 0.
  if (
    !stat.team &&
    !box.tables.some((t) => t.rows.some((r) => r.player.id === input.playerId))
  )
    return null
  const count = (
    table: string,
    names: ReadonlyArray<string>,
    part: 0 | 1,
  ): number => {
    let n = 0
    for (const t of box.tables) {
      if (!t.title.endsWith(` ${table}`)) continue
      const columns = names
        .map((c) => t.columns.indexOf(c))
        .filter((i) => i >= 0)
      if (columns.length === 0) continue
      const rows = stat.team
        ? side && t.side === side
          ? t.rows
          : []
        : t.rows.filter((r) => r.player.id === input.playerId)
      for (const r of rows)
        for (const c of columns) n += cell(r.values[c], part)
    }
    return n
  }
  const current =
    count(stat.table ?? '', stat.columns ?? [], stat.part ?? 0) +
    (stat.also ? count(stat.also.table, stat.also.columns, 0) : 0)
  return { current, target, label: stat.label }
}
