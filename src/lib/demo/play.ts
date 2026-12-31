/**
 * The demo's Games, played out by dice (docs/adr/0027): the same seed always
 * plays the same Game, so every Worker agrees on it without storing it. A
 * Play is `at` minutes after the start; a Game so far is the Plays up to
 * then. Pure.
 */

import { TEAMS, playersOf } from './cast'
import type { DemoPlayer, TeamKey } from './cast'
import type { GameBox, Json, Side, Significance } from '@/lib/model/types'
import type { TimelinePlayer } from '@/lib/model/timeline'

/** Minutes from the start to the Final. */
export const GAME_MINUTES = 250

export interface DemoPlay {
  at: number
  segment: number
  segmentLabel: string
  away: number
  home: number
  side: Side | null
  milestone: 'start' | 'segment_end' | 'final' | null
  type: string | null
  significance: Significance | null
  description: string
  players: Array<TimelinePlayer>
  detail: Json
  /** What it added to each Player's line. */
  stats: Array<[playerId: string, stat: string, amount: number]>
  /** Football: down, distance and who has the ball, after it. */
  next?: { downDistance: string; possession: string }
}

export type Lines = Map<string, Record<string, number>>

/** Dice that always fall the same way for a seed (mulberry32). */
function dice(seed: number): () => number {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) | 0
    let t = Math.imul(a ^ (a >>> 15), 1 | a)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

const QUARTERS = ['Q1', 'Q2', 'Q3', 'Q4']
const named = (p: DemoPlayer, role: string): TimelinePlayer => ({
  id: p.id,
  name: p.name,
  role,
})

function clock(done: number, minutes: number): string {
  const left = Math.max(0, Math.round((1 - done) * minutes * 60))
  return `${Math.floor(left / 60)}:${String(left % 60).padStart(2, '0')}`
}

/** Play `count` Plays, four quarters of them, with the breaks between. */
function quarters(
  away: TeamKey,
  home: TeamKey,
  count: number,
  minutes: number,
  opening: string,
  next: (
    label: string,
    score: { away: number; home: number },
  ) => Omit<
    DemoPlay,
    'at' | 'segment' | 'segmentLabel' | 'away' | 'home' | 'milestone'
  >,
): Array<DemoPlay> {
  const score = { away: 0, home: 0 }
  const out: Array<DemoPlay> = []
  const mark = (
    milestone: NonNullable<DemoPlay['milestone']>,
    at: number,
    segment: number,
    segmentLabel: string,
    description: string,
  ) =>
    out.push({
      at,
      segment,
      segmentLabel,
      ...score,
      side: null,
      milestone,
      type: null,
      significance: null,
      description,
      players: [],
      detail: null,
      stats: [],
    })
  const each = count / 4
  mark('start', 0, 0, 'Q1', opening)
  for (let i = 0; i < count; i++) {
    const segment = Math.floor(i / each)
    const label = `${QUARTERS[segment]} ${clock(((i % each) + 1) / each, minutes)}`
    const play = next(label, score)
    const at = ((i + 1) * (GAME_MINUTES - 2)) / count
    out.push({
      ...play,
      at,
      segment,
      segmentLabel: label,
      ...score,
      milestone: null,
    })
    if ((i + 1) % each === 0) {
      const line = `${TEAMS[away].abbreviation} ${score.away}, ${TEAMS[home].abbreviation} ${score.home}`
      if (segment < 3)
        mark(
          'segment_end',
          at + 0.2,
          segment,
          `End ${QUARTERS[segment]}`,
          `End of ${QUARTERS[segment]}: ${line}`,
        )
      else mark('final', GAME_MINUTES, 3, 'Final', `Final: ${line}`)
    }
  }
  return out
}

export function basketball(
  away: TeamKey,
  home: TeamKey,
  seed: number,
): Array<DemoPlay> {
  const roll = dice(seed)
  const squads = { away: playersOf(away), home: playersOf(home) }
  let side: Side = 'home'
  const pick = (from: Side, not?: DemoPlayer): DemoPlayer => {
    const squad = squads[from].filter((p) => p !== not)
    // The first few shoot most.
    return squad[Math.floor(roll() ** 1.6 * squad.length)]
  }
  return quarters(away, home, 184, 12, 'Tip-off', (_, score) => {
    side = side === 'away' ? 'home' : 'away'
    const mine = side
    const other: Side = mine === 'away' ? 'home' : 'away'
    const shooter = pick(mine)
    const r = roll()
    const tied = score[mine] <= score[other]
    const basket = (
      points: number,
      type: string,
      words: string,
      assist?: DemoPlayer,
    ) => {
      score[mine] += points
      const lead = tied && score[mine] > score[other]
      return {
        side: mine,
        type,
        significance: lead ? ('scoring' as const) : ('routine' as const),
        description: `${shooter.name} ${words}${assist ? ` (${assist.name} assists)` : ''}`,
        players: [
          named(shooter, 'shooter'),
          ...(assist ? [named(assist, 'assist')] : []),
        ],
        detail: { type, points, shot: true },
        stats: [
          [shooter.id, 'PTS', points],
          ...(points === 3 ? [[shooter.id, '3PT', 1]] : []),
          ...(assist ? [[assist.id, 'AST', 1]] : []),
        ] as DemoPlay['stats'],
      }
    }
    const feet = 5 + Math.floor(roll() * 14)
    if (r < 0.14)
      return basket(
        3,
        'Jump Shot',
        `makes ${23 + Math.floor(roll() * 5)}-foot three point jumper`,
        roll() < 0.8 ? pick(mine, shooter) : undefined,
      )
    if (r < 0.32) return basket(2, 'Jump Shot', `makes ${feet}-foot jumper`)
    if (r < 0.46)
      return basket(
        2,
        'Driving Layup Shot',
        'makes driving layup',
        roll() < 0.6 ? pick(mine, shooter) : undefined,
      )
    if (r < 0.52)
      return basket(2, 'Dunk Shot', 'makes alley oop dunk', pick(mine, shooter))
    if (r < 0.61)
      return basket(1, 'Free Throw - 2 of 2', 'makes free throw 2 of 2')
    const defender = pick(other)
    const swing = (
      type: string,
      description: string,
      role: string,
      stat: string,
    ) => ({
      side: other,
      type,
      significance: 'notable' as const,
      description,
      players: [named(shooter, 'shooter'), named(defender, role)],
      detail: { type, points: 0, shot: false },
      stats: [[defender.id, stat, 1]] as DemoPlay['stats'],
    })
    if (r < 0.65)
      return swing(
        'Bad Pass Turnover',
        `${shooter.name} bad pass (${defender.name} steals)`,
        'steal',
        'STL',
      )
    if (r < 0.69)
      return swing(
        'Layup Shot',
        `${defender.name} blocks ${shooter.name}'s layup`,
        'blocker',
        'BLK',
      )
    return {
      side: other,
      type: 'Defensive Rebound',
      significance: 'routine',
      description: `${shooter.name} misses ${feet}-foot jumper, ${defender.name} defensive rebound`,
      players: [named(defender, 'rebounder'), named(shooter, 'shooter')],
      detail: { type: 'Defensive Rebound', points: 0, shot: true },
      stats: [[defender.id, 'REB', 1]],
    }
  })
}

const ORDINAL = ['1st', '2nd', '3rd', '4th']

export function football(
  away: TeamKey,
  home: TeamKey,
  seed: number,
): Array<DemoPlay> {
  const roll = dice(seed)
  const between = (from: number, to: number) =>
    from + Math.floor(roll() * (to - from + 1))
  const keys = { away, home }
  let side: Side = 'away'
  // Yards from their own goal line.
  let spot = 25
  let down = 1
  let toGo = 10
  const other = (): Side => (side === 'away' ? 'home' : 'away')
  const turnOver = (at: number) => {
    side = other()
    spot = Math.min(95, Math.max(5, at))
    down = 1
    toGo = 10
  }
  const where = () =>
    spot === 50
      ? '50'
      : spot < 50
        ? `${keys[side]} ${spot}`
        : `${keys[other()]} ${100 - spot}`
  const downDistance = () =>
    `${ORDINAL[down - 1]} & ${toGo >= 100 - spot ? 'Goal' : toGo} at ${where()}`

  return quarters(away, home, 168, 15, 'Kickoff', (_, score) => {
    const mine = side
    const [qb, rb, wr1, wr2, te, k] = playersOf(keys[mine])
    const before = downDistance()
    const facing = down
    const distance = toGo
    const done = (
      type: string,
      description: string,
      significance: Significance,
      players: Array<TimelinePlayer>,
      stats: DemoPlay['stats'],
      yards: number | null = null,
      isTurnover = false,
    ) => ({
      side: mine,
      type,
      significance,
      description,
      players,
      stats,
      detail: {
        type,
        yards,
        before,
        after: downDistance(),
        down: facing,
        distance,
        isTurnover,
      },
      next: { downDistance: downDistance(), possession: keys[side] },
    })
    if (down === 4) {
      if (spot < 60) {
        const kick = between(36, 52)
        turnOver(100 - spot - kick < 5 ? 20 : 100 - spot - kick)
        return done(
          'Punt',
          `${keys[mine]} punts ${kick} yards`,
          'routine',
          [],
          [],
        )
      }
      const long = 100 - spot + 17
      const good = roll() < 0.86
      if (good) score[mine] += 3
      turnOver(good ? 25 : 100 - spot)
      return done(
        good ? 'Field Goal Good' : 'Field Goal Missed',
        `${k.name} ${long} yd field goal is ${good ? 'GOOD' : 'no good'}`,
        good ? 'scoring' : 'notable',
        [named(k, 'scorer')],
        good ? [[k.id, 'FG', 1]] : [],
        long,
      )
    }
    const pass = roll() < 0.57
    const r = roll()
    if (pass && r < 0.025) {
      const thief = playersOf(keys[other()])[4]
      turnOver(100 - spot - between(5, 20))
      return done(
        'Pass Interception Return',
        `${qb.name} pass intercepted by ${thief.name}`,
        'notable',
        [named(qb, 'passer'), named(thief, 'interceptedBy')],
        [
          [qb.id, 'ATT', 1],
          [qb.id, 'INT', 1],
        ],
        null,
        true,
      )
    }
    const target = [wr1, wr1, wr2, te, rb][Math.floor(roll() * 5)]
    const sacked = pass && r < 0.08
    const caught = pass && !sacked && r < 0.72
    const gained = sacked
      ? -between(3, 9)
      : pass
        ? caught
          ? roll() < 0.13
            ? between(20, 44)
            : between(3, 15)
          : 0
        : roll() < 0.06
          ? between(15, 34)
          : between(-1, 8)
    const yards = Math.max(Math.min(gained, 100 - spot), 1 - spot)
    spot += yards
    const touchdown = spot >= 100
    if (touchdown) {
      score[mine] += 7
      turnOver(25)
    } else if (yards >= toGo) {
      down = 1
      toGo = Math.min(10, 100 - spot)
    } else {
      down++
      toGo -= yards
    }
    const big: Significance = touchdown
      ? 'scoring'
      : yards >= 20
        ? 'notable'
        : 'routine'
    const kick = touchdown ? `, TOUCHDOWN (${k.name} kick)` : ''
    if (sacked)
      return done(
        'Sack',
        `${qb.name} sacked for ${-yards} yards`,
        'notable',
        [named(qb, 'passer')],
        [],
        yards,
      )
    if (pass && !caught)
      return done(
        'Pass Incompletion',
        `${qb.name} pass incomplete to ${target.name}`,
        'routine',
        [named(qb, 'passer'), named(target, 'receiver')],
        [[qb.id, 'ATT', 1]],
        0,
      )
    if (pass)
      return done(
        touchdown ? 'Passing Touchdown' : 'Pass Reception',
        `${qb.name} pass complete to ${target.name} for ${yards} yards${kick}`,
        big,
        [named(qb, 'passer'), named(target, 'receiver')],
        [
          [qb.id, 'ATT', 1],
          [qb.id, 'CMP', 1],
          [qb.id, 'PASSYDS', yards],
          [target.id, 'REC', 1],
          [target.id, 'RECYDS', yards],
          ...((touchdown
            ? [
                [qb.id, 'PASSTD', 1],
                [target.id, 'RECTD', 1],
                [k.id, 'XP', 1],
              ]
            : []) as DemoPlay['stats']),
        ],
        yards,
      )
    return done(
      touchdown ? 'Rushing Touchdown' : 'Rush',
      `${rb.name} rush for ${yards} ${Math.abs(yards) === 1 ? 'yard' : 'yards'}${kick}`,
      big,
      [named(rb, 'rusher')],
      [
        [rb.id, 'CAR', 1],
        [rb.id, 'RUSHYDS', yards],
        ...((touchdown
          ? [
              [rb.id, 'RUSHTD', 1],
              [k.id, 'XP', 1],
            ]
          : []) as DemoPlay['stats']),
      ],
      yards,
    )
  })
}

/** Today's finished hockey Game, the same every day: the Anchors win. */
export function hockey(): Array<DemoPlay> {
  const [awayC, awayW, awayD] = playersOf('KLL')
  const [homeC, homeW, homeD] = playersOf('IHA')
  const goals: Array<[number, Side, DemoPlayer, DemoPlayer, string]> = [
    [31, 'home', homeC, homeW, '1st 8:12'],
    [74, 'away', awayW, awayC, '2nd 16:40'],
    [102, 'home', homeW, homeD, '2nd 5:27'],
    [151, 'away', awayC, awayD, '3rd 13:03'],
    [176, 'home', homeC, homeD, '3rd 4:51'],
  ]
  const score = { away: 0, home: 0 }
  const mark = (
    at: number,
    milestone: 'start' | 'final',
    segmentLabel: string,
    description: string,
  ): DemoPlay => ({
    at,
    segment: milestone === 'start' ? 0 : 2,
    segmentLabel,
    ...score,
    side: null,
    milestone,
    type: null,
    significance: null,
    description,
    players: [],
    detail: null,
    stats: [],
  })
  const out = [mark(0, 'start', '1st', 'Puck drop')]
  for (const [at, side, scorer, assist, segmentLabel] of goals) {
    score[side]++
    out.push({
      at,
      segment: Number(segmentLabel[0]) - 1,
      segmentLabel,
      ...score,
      side,
      milestone: null,
      type: 'goal',
      significance: 'scoring',
      description: `${scorer.name} goal, wrist shot (${assist.name})`,
      players: [named(scorer, 'scorer'), named(assist, 'assist')],
      detail: { shotType: 'wrist', strength: null },
      stats: [
        [scorer.id, 'G', 1],
        [assist.id, 'A', 1],
      ],
    })
  }
  out.push(mark(190, 'final', 'Final', 'Final: KLL 2, IHA 3'))
  return out
}

export function linesOf(plays: ReadonlyArray<DemoPlay>): Lines {
  const out: Lines = new Map()
  for (const play of plays)
    for (const [id, stat, amount] of play.stats) {
      const line = out.get(id) ?? {}
      line[stat] = (line[stat] ?? 0) + amount
      out.set(id, line)
    }
  return out
}

const TABLES: Record<string, Array<[string, Array<string>, string]>> = {
  nba: [['Players', ['PTS', 'REB', 'AST', '3PT', 'STL', 'BLK'], '']],
  nfl: [
    ['Passing', ['C/ATT', 'YDS', 'TD', 'INT'], 'ATT'],
    ['Rushing', ['CAR', 'YDS', 'TD'], 'CAR'],
    ['Receiving', ['REC', 'YDS', 'TD'], 'REC'],
  ],
  nhl: [['Skaters', ['G', 'A', 'P'], '']],
}

/** A Player's box score cells for one table. */
function cells(table: string, s: Record<string, number>) {
  const n = (stat: string) => s[stat] ?? 0
  switch (table) {
    case 'Passing':
      return [`${n('CMP')}/${n('ATT')}`, n('PASSYDS'), n('PASSTD'), n('INT')]
    case 'Rushing':
      return [n('CAR'), n('RUSHYDS'), n('RUSHTD')]
    case 'Receiving':
      return [n('REC'), n('RECYDS'), n('RECTD')]
    case 'Skaters':
      return [n('G'), n('A'), n('G') + n('A')]
    default:
      return ['PTS', 'REB', 'AST', '3PT', 'STL', 'BLK'].map(n)
  }
}

export function boxOf(
  away: TeamKey,
  home: TeamKey,
  plays: ReadonlyArray<DemoPlay>,
): GameBox {
  const { league } = TEAMS[away]
  const names = league === 'nhl' ? ['1', '2', '3'] : ['1', '2', '3', '4']
  const reached = Math.max(0, ...plays.map((p) => p.segment))
  const last = plays.at(-1)
  const line = (side: Side) => {
    let before = 0
    return names.map((_, i) => {
      if (i > reached) return null
      const end = plays.filter((p) => p.segment <= i).at(-1)?.[side] ?? 0
      const scored = end - before
      before = end
      return scored
    })
  }
  const lines = linesOf(plays)
  return {
    linescore: {
      segments: names,
      away: line('away'),
      home: line('home'),
      totalColumns: ['T'],
      awayTotals: [last?.away ?? 0],
      homeTotals: [last?.home ?? 0],
    },
    tables: TABLES[league].flatMap(([title, columns, needs]) =>
      (['away', 'home'] as const).map((side) => {
        const key = side === 'away' ? away : home
        return {
          side,
          title: `${key} ${title}`,
          columns,
          rows: playersOf(key).flatMap((p) => {
            const stats = lines.get(p.id) ?? {}
            if (needs && !stats[needs]) return []
            return [
              {
                player: { id: p.id, name: p.name },
                note: p.position,
                sub: false,
                values: cells(title, stats),
              },
            ]
          }),
        }
      }),
    ),
  }
}
