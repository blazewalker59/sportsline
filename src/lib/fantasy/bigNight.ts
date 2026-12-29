/**
 * Big night (CONTEXT.md, "Big night"): when what an Available player has
 * done tonight is worth a card. Every number the bar is made of is in
 * `BARS`, set by replaying two seasons of play-by-play (the backtest is
 * described in docs/adr/0020). What's done is compared with a normal full
 * game, never projected. Pure.
 */

import type { GameBox } from '@/lib/model/types'
import type { bigNightFigureSchema } from '@/lib/api/schemas'
import type { z } from 'zod'
import type { WireAvailable, WireSeasonStat } from './freeAgents'
import type { FantasySport } from './sports'

/** Sports whose bar held up on dates it wasn't set on. Baseball's didn't. */
export type BigNightSport = Exclude<FantasySport, 'baseball'>

export const BARS = {
  basketball: {
    /** Times their normal: the better of the season's and the last 15 days'. */
    times: 1.8,
    /** Points tonight, by ESPN's default scoring. */
    points: 55,
    minutes: 18,
    /** Minutes a game lately: a regular, not a one-night fill-in. */
    usualMinutes: 27,
    /** Games this season before there's a normal to compare with. */
    games: 3,
    /** A lead this big from the fourth quarter on is garbage time. */
    blowout: 25,
  },
  football: {
    /** Times the week's projection. */
    times: 2,
    points: 18,
    /** Carries and targets. */
    touches: 10,
    quarterback: { times: 1.6, points: 25 },
  },
} as const

/** Cards a Viewer gets in one night, across their leagues. */
export const CARDS_A_NIGHT = 3
/** A dismissed Player stays away from that league this long. */
export const DISMISSED_MS = 7 * 86_400_000

/** The sports turned on: `BIG_NIGHT_SPORTS`, "basketball,football". Unset or empty: none. */
export function sportsOn(setting: string | undefined): Set<BigNightSport> {
  const on = (setting ?? '').split(',').map((s) => s.trim())
  return new Set(
    (['basketball', 'football'] as const).filter((s) => on.includes(s)),
  )
}

/** ESPN's stat ids, by what a box score calls them. */
const STAT = {
  basketball: {
    PTS: 0,
    BLK: 1,
    STL: 2,
    AST: 3,
    REB: 6,
    TO: 11,
    FGM: 13,
    FGA: 14,
    FTM: 15,
    FTA: 16,
    '3PM': 17,
    MIN: 40,
  },
  football: {
    PASS: 3,
    PASS_TD: 4,
    INT: 20,
    CAR: 23,
    RUSH: 24,
    RUSH_TD: 25,
    REC_YDS: 42,
    REC_TD: 43,
    REC: 53,
    TGT: 58,
  },
} as const

const GAMES_PLAYED = { basketball: 42, football: 210 } as const

/** ESPN's default points for a stat. */
const WORTH: Record<BigNightSport, Readonly<Record<number, number>>> = {
  basketball: {
    0: 1,
    1: 4,
    2: 4,
    3: 2,
    6: 1,
    11: -2,
    13: 2,
    14: -1,
    15: 1,
    16: -1,
    17: 1,
  },
  football: {
    3: 0.04,
    4: 4,
    20: -2,
    24: 0.1,
    25: 6,
    42: 0.1,
    43: 6,
    53: 1,
  },
}

/** What a Player has done, by ESPN's stat id. */
export type Line = Record<number, number>

export interface BoxLine {
  /** Our Player. */
  playerId: string
  line: Line
}

const pair = (v: string) => v.split(/[-/]/).map(Number)

/** Every matched Player's line in a stored box score. */
export function linesOf(sport: BigNightSport, box: GameBox): Array<BoxLine> {
  const lines = new Map<string, Line>()
  for (const table of box.tables)
    for (const row of table.rows) {
      const id = row.player.id
      if (!id) continue
      const line = lines.get(id) ?? {}
      const cell = (column: string) => {
        const i = table.columns.indexOf(column)
        return i < 0 ? '' : String(row.values[i] ?? '')
      }
      const put = (stat: number, value: number) => {
        if (Number.isFinite(value)) line[stat] = (line[stat] ?? 0) + value
      }
      if (sport === 'basketball') {
        const s = STAT.basketball
        for (const c of [
          'MIN',
          'PTS',
          'REB',
          'AST',
          'STL',
          'BLK',
          'TO',
        ] as const)
          put(s[c], parseFloat(cell(c)))
        const [fgm, fga] = pair(cell('FG'))
        const [ftm, fta] = pair(cell('FT'))
        const [threes] = pair(cell('3PT'))
        put(s.FGM, fgm)
        put(s.FGA, fga)
        put(s.FTM, ftm)
        put(s.FTA, fta)
        put(s['3PM'], threes)
      } else {
        const s = STAT.football
        const n = (c: string) => parseFloat(cell(c))
        if (table.title.endsWith(' Passing')) {
          put(s.PASS, n('YDS'))
          put(s.PASS_TD, n('TD'))
          put(s.INT, n('INT'))
        } else if (table.title.endsWith(' Rushing')) {
          put(s.CAR, n('CAR'))
          put(s.RUSH, n('YDS'))
          put(s.RUSH_TD, n('TD'))
        } else if (table.title.endsWith(' Receiving')) {
          put(s.REC, n('REC'))
          put(s.TGT, n('TGTS'))
          put(s.REC_YDS, n('YDS'))
          put(s.REC_TD, n('TD'))
        } else continue
      }
      lines.set(id, line)
    }
  return [...lines].map(([playerId, line]) => ({ playerId, line }))
}

/** A line in ESPN's default points. */
export function defaultPoints(sport: BigNightSport, line: Line): number {
  let sum = 0
  for (const [id, worth] of Object.entries(WORTH[sport]))
    sum += (line[Number(id)] ?? 0) * worth
  return sum
}

const touches = (line: Line) =>
  (line[STAT.football.CAR] ?? 0) + (line[STAT.football.TGT] ?? 0)

/**
 * Whether a line alone could clear the bar, before asking ESPN about the
 * Player: nearly everyone's can't.
 */
export function couldBeBig(
  sport: BigNightSport,
  line: Line,
  game: { score: { away: number; home: number }; late: boolean },
): boolean {
  const points = defaultPoints(sport, line)
  if (sport === 'basketball') {
    const bar = BARS.basketball
    return (
      points >= bar.points &&
      (line[STAT.basketball.MIN] ?? 0) >= bar.minutes &&
      !(game.late && Math.abs(game.score.away - game.score.home) >= bar.blowout)
    )
  }
  const bar = BARS.football
  return (
    points >= bar.quarterback.points ||
    (points >= bar.points && touches(line) >= bar.touches)
  )
}

type Wire = NonNullable<WireAvailable['player']>

const numbers = (stats: WireSeasonStat['stats']): Line =>
  Object.fromEntries(
    Object.entries(stats ?? {}).map(([id, n]) => [Number(id), Number(n)]),
  )

const spanOf = (p: Wire, season: number, split: number) =>
  p.stats?.find(
    (l) =>
      (l.statSourceId ?? 0) === 0 &&
      l.statSplitTypeId === split &&
      l.seasonId === season,
  )

/** A Player's normal full game. */
export interface Normal {
  /** In the league's own points, or ESPN's default in a category league. */
  points: number
  /** Football's is the week's projection. */
  kind: 'avg' | 'proj'
  /** Per game this season, by stat id. */
  line: Line
}

export interface BigNight {
  /** Tonight, in the league's own points; null in a category league. */
  points: number | null
  normal: Normal
}

/** Tonight in the league's own points, as ESPN has it; null when it doesn't. */
export function leaguePoints(p: Wire, period: number | null): number | null {
  if (period === null) return null
  const tonight = p.stats?.filter(
    (l) =>
      (l.statSourceId ?? 0) === 0 &&
      (l.statSplitTypeId === 1 || l.statSplitTypeId === 5) &&
      l.scoringPeriodId === period &&
      l.appliedTotal !== undefined,
  )
  // A day with two Games counts both, as the league does.
  return tonight?.length
    ? tonight.reduce((n, l) => n + (l.appliedTotal ?? 0), 0)
    : null
}

/**
 * The bar itself, with what ESPN knows of the Player: null when tonight
 * isn't big against their normal.
 */
export function bigNight(
  sport: BigNightSport,
  line: Line,
  p: Wire,
  league: { season: number; period: number | null; categories: boolean },
): BigNight | null {
  const season = spanOf(p, league.season, 0)
  const recent = spanOf(p, league.season, 2)
  const games = Number(season?.stats?.[GAMES_PLAYED[sport]] ?? 0)
  const perGame = season?.averageStats
    ? numbers(season.averageStats)
    : Object.fromEntries(
        Object.entries(numbers(season?.stats)).map(([id, n]) => [
          id,
          games > 0 ? n / games : 0,
        ]),
      )
  const byDefault = defaultPoints(sport, line)
  const own = league.categories ? null : leaguePoints(p, league.period)
  const tonight = own ?? byDefault

  if (sport === 'basketball') {
    const bar = BARS.basketball
    if (!season || games < bar.games || byDefault < bar.points) return null
    if ((line[STAT.basketball.MIN] ?? 0) < bar.minutes) return null
    const minutes = Number(
      (recent?.averageStats ?? season.averageStats)?.[STAT.basketball.MIN] ?? 0,
    )
    if (minutes < bar.usualMinutes) return null
    const span = (s: WireSeasonStat | undefined) =>
      (own === null
        ? s?.averageStats && defaultPoints(sport, numbers(s.averageStats))
        : s?.appliedAverage) ?? 0
    const normal = Math.max(span(season), span(recent))
    if (normal <= 0 || tonight < bar.times * normal) return null
    return {
      points: own,
      normal: { points: normal, kind: 'avg', line: perGame },
    }
  }

  const qb = p.defaultPositionId === 1
  // Runners, receivers and tight ends; the backtest covered nobody else.
  if (!qb && ![2, 3, 4].includes(p.defaultPositionId ?? 0)) return null
  const bar = qb ? BARS.football.quarterback : BARS.football
  if (byDefault < bar.points) return null
  if (!qb && touches(line) < BARS.football.touches) return null
  const projected = p.stats?.find(
    (l) =>
      l.statSourceId === 1 &&
      l.statSplitTypeId === 1 &&
      l.seasonId === league.season &&
      l.scoringPeriodId === league.period,
  )
  // Nobody projected them to play: anything is a surprise.
  const normal =
    (own === null
      ? projected && defaultPoints(sport, numbers(projected.stats))
      : projected?.appliedTotal) ?? 0
  if (tonight < bar.times * normal) return null
  return {
    points: own ?? byDefault,
    normal: { points: normal, kind: 'proj', line: perGame },
  }
}

export type BigNightFigure = z.output<typeof bigNightFigureSchema>

const one = (n: number) => {
  const r = Math.round(n * 10) / 10
  return Number.isInteger(r) ? String(r) : r.toFixed(1)
}

/** What a card can show, in the order it prefers them, by sport. */
const SHOWN: Record<BigNightSport, ReadonlyArray<[number, string]>> = {
  basketball: [
    [STAT.basketball.PTS, 'Points'],
    [STAT.basketball['3PM'], '3PM'],
    [STAT.basketball.REB, 'Rebounds'],
    [STAT.basketball.AST, 'Assists'],
    [STAT.basketball.STL, 'Steals'],
    [STAT.basketball.BLK, 'Blocks'],
  ],
  football: [
    [STAT.football.PASS, 'Pass yards'],
    [STAT.football.PASS_TD, 'Pass TD'],
    [STAT.football.RUSH, 'Rush yards'],
    [STAT.football.RUSH_TD, 'Rush TD'],
    [STAT.football.REC, 'Catches'],
    [STAT.football.REC_YDS, 'Rec yards'],
    [STAT.football.REC_TD, 'Rec TD'],
  ],
}

/**
 * The three figures on a card, each over its normal: what added most to
 * the night beyond the Player's usual, then the league's own points (a
 * category league: a third stat).
 */
export function figuresOf(
  sport: BigNightSport,
  line: Line,
  night: BigNight,
): Array<BigNightFigure> {
  const usual = (id: number) => night.normal.line[id] ?? 0
  const above = (id: number) =>
    ((line[id] ?? 0) - usual(id)) * (WORTH[sport][id] ?? 0)
  const chosen = SHOWN[sport]
    .filter(([id]) => (line[id] ?? 0) > 0)
    .map(([id, label], order) => ({ id, label, order, above: above(id) }))
    .sort((a, b) => b.above - a.above)
    .slice(0, night.points === null ? 3 : 2)
    .sort((a, b) => a.order - b.order)
    .map(({ id, label }) => ({
      label,
      value: one(line[id] ?? 0),
      normal: `${one(usual(id))} avg`,
    }))
  return night.points === null
    ? chosen
    : [
        ...chosen,
        {
          label: 'Fantasy',
          value: one(night.points),
          normal: `${one(night.normal.points)} ${night.normal.kind}`,
        },
      ]
}

/** What an Alert would have said: kept to judge the bar, never sent. */
export function alertText(
  name: string,
  league: string,
  waivers: boolean,
  figures: ReadonlyArray<BigNightFigure>,
): string {
  const said = figures.map((f) => `${f.value} ${f.label} (${f.normal})`)
  return `${name}: ${said.join(', ')}. ${waivers ? 'On waivers' : 'Available'} in ${league}.`
}
