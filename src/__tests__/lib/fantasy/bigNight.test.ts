/** The Big night bar (docs/adr/0020). */

import { describe, expect, it } from 'vitest'
import type { GameBox } from '@/lib/model/types'
import type { WireAvailable } from '@/lib/fantasy/freeAgents'
import {
  bigNight,
  couldBeBig,
  defaultPoints,
  figuresOf,
  linesOf,
  sportsOn,
} from '@/lib/fantasy/bigNight'

const NBA_COLUMNS = [
  'MIN',
  'PTS',
  'REB',
  'AST',
  'FG',
  '3PT',
  'FT',
  'STL',
  'BLK',
  'TO',
  '+/-',
]
const row = (id: string | null, values: Array<string>) => ({
  player: { id, name: 'P' },
  note: null,
  sub: false,
  values,
})
const box = (tables: GameBox['tables']) => ({ tables }) as GameBox

// 33 + 6 threes + 24 − 20 + 3 − 4 + 5 + 14 + 8 + 0 − 4 = 65.
const BIG = ['31', '33', '5', '7', '12-20', '6-11', '3-4', '2', '0', '2', '+12']
const nba = linesOf(
  'basketball',
  box([
    {
      side: 'away',
      title: 'PHX',
      columns: NBA_COLUMNS,
      rows: [
        row('pl_1', BIG),
        row(null, BIG),
        row('pl_2', ['', '', '', '', '', '', '', '', '', '', '']),
      ],
    },
  ]),
)
const line = nba[0].line
const close = { score: { away: 82, home: 77 }, late: true }

const wire = (
  over: {
    avg?: number
    recent?: number
    minutes?: number
    games?: number
    tonight?: number | null
    period?: number
  } = {},
) =>
  ({
    id: 9,
    defaultPositionId: 1,
    stats: [
      {
        statSourceId: 0,
        statSplitTypeId: 0,
        seasonId: 2027,
        scoringPeriodId: 0,
        appliedAverage: over.avg ?? 24.6,
        stats: { '42': over.games ?? 20 },
        averageStats: { '0': 12.4, '17': 2.1, '6': 3, '40': 28 },
      },
      {
        statSourceId: 0,
        statSplitTypeId: 2,
        seasonId: 2027,
        scoringPeriodId: 0,
        appliedAverage: over.recent ?? 26,
        averageStats: { '0': 14, '40': over.minutes ?? 30 },
      },
      ...(over.tonight === null
        ? []
        : [
            {
              statSourceId: 0,
              statSplitTypeId: 5,
              seasonId: 2027,
              scoringPeriodId: over.period ?? 70,
              appliedTotal: over.tonight ?? 48.5,
            },
          ]),
    ],
  }) satisfies WireAvailable['player']
const points = { season: 2027, period: 70, categories: false }

describe('linesOf', () => {
  it('reads a basketball line as ESPN counts it, leaving out who isn’t matched', () => {
    expect(nba.map((l) => l.playerId)).toEqual(['pl_1', 'pl_2'])
    expect(line).toMatchObject({ 0: 33, 17: 6, 13: 12, 14: 20, 40: 31 })
    expect(defaultPoints('basketball', line)).toBe(65)
    expect(nba[1].line).toEqual({})
  })

  it('adds a football Player’s tables together, and ignores defense', () => {
    const [p] = linesOf(
      'football',
      box([
        {
          side: 'home',
          title: 'NYG Rushing',
          columns: ['CAR', 'YDS', 'AVG', 'TD', 'LONG'],
          rows: [row('pl_1', ['14', '92', '6.6', '1', '31'])],
        },
        {
          side: 'home',
          title: 'NYG Receiving',
          columns: ['REC', 'YDS', 'AVG', 'TD', 'LONG', 'TGTS'],
          rows: [row('pl_1', ['4', '38', '9.5', '0', '14', '5'])],
        },
        {
          side: 'home',
          title: 'NYG Defense',
          columns: ['TOT', 'TD'],
          rows: [row('pl_1', ['1', '1'])],
        },
      ]),
    )
    expect(p.line).toMatchObject({
      23: 14,
      24: 92,
      25: 1,
      53: 4,
      58: 5,
      42: 38,
    })
    expect(defaultPoints('football', p.line)).toBeCloseTo(23)
  })
})

describe('couldBeBig', () => {
  it('asks about nobody in garbage time, or without the minutes', () => {
    expect(couldBeBig('basketball', line, close)).toBe(true)
    expect(
      couldBeBig('basketball', line, {
        score: { away: 110, home: 80 },
        late: true,
      }),
    ).toBe(false)
    expect(
      couldBeBig('basketball', line, {
        score: { away: 70, home: 40 },
        late: false,
      }),
    ).toBe(true)
    expect(couldBeBig('basketball', { ...line, 40: 17 }, close)).toBe(false)
  })

  it('wants touches in football, but not of a passer', () => {
    expect(
      couldBeBig('football', { 42: 120, 43: 1, 53: 4, 58: 6 }, close),
    ).toBe(false)
    expect(
      couldBeBig('football', { 42: 120, 43: 1, 53: 4, 58: 8 }, close),
    ).toBe(true)
    expect(couldBeBig('football', { 3: 330, 4: 4 }, close)).toBe(true)
  })
})

describe('bigNight', () => {
  it('compares with a normal full game in the league’s own points', () => {
    expect(bigNight('basketball', line, wire(), points)).toMatchObject({
      points: 48.5,
      normal: { points: 26, kind: 'avg' },
    })
    // Lately they do this often: 48.5 isn't 1.8 times 27.
    expect(
      bigNight('basketball', line, wire({ recent: 27 }), points),
    ).toBeNull()
  })

  it('leaves out fill-ins, and anyone without a normal yet', () => {
    expect(
      bigNight('basketball', line, wire({ minutes: 26 }), points),
    ).toBeNull()
    expect(bigNight('basketball', line, wire({ games: 2 }), points)).toBeNull()
  })

  it('never takes another day’s line for tonight’s', () => {
    // ESPN has nothing for tonight yet: our box score stands in.
    expect(
      bigNight('basketball', line, wire({ period: 69, tonight: 90 }), points),
    ).toMatchObject({ points: null })
  })

  it('has no Fantasy points in a category league', () => {
    const night = bigNight('basketball', line, wire(), {
      ...points,
      categories: true,
    })
    expect(night).toMatchObject({ points: null })
    expect(figuresOf('basketball', line, night!)).toHaveLength(3)
  })

  it('goes by football’s projection for the week, and a lower bar for passers', () => {
    const p = (position: number, projected: number, tonight: number) => ({
      defaultPositionId: position,
      stats: [
        {
          statSourceId: 1,
          statSplitTypeId: 1,
          seasonId: 2026,
          scoringPeriodId: 16,
          appliedTotal: projected,
        },
        {
          statSourceId: 1,
          statSplitTypeId: 1,
          seasonId: 2026,
          scoringPeriodId: 15,
          appliedTotal: 1,
        },
        {
          statSourceId: 0,
          statSplitTypeId: 1,
          seasonId: 2026,
          scoringPeriodId: 16,
          appliedTotal: tonight,
        },
      ],
    })
    const league = { season: 2026, period: 16, categories: false }
    const run = { 23: 16, 24: 110, 25: 1, 58: 1 }
    const pass = { 3: 330, 4: 4 }
    expect(bigNight('football', run, p(2, 8.5, 17), league)).toMatchObject({
      normal: { points: 8.5, kind: 'proj' },
    })
    expect(bigNight('football', run, p(2, 8.6, 17), league)).toBeNull()
    expect(bigNight('football', pass, p(1, 17, 29.2), league)).not.toBeNull()
    // A kicker or a defense was never in the backtest.
    expect(bigNight('football', run, p(16, 1, 30), league)).toBeNull()
  })
})

describe('figuresOf', () => {
  it('shows what stood out, each over its normal, then Fantasy', () => {
    const night = bigNight('basketball', line, wire(), points)!
    expect(figuresOf('basketball', line, night)).toEqual([
      { label: 'Points', value: '33', normal: '12.4 avg' },
      { label: 'Assists', value: '7', normal: '0 avg' },
      { label: 'Fantasy', value: '48.5', normal: '26 avg' },
    ])
  })
})

describe('sportsOn', () => {
  it('is off unless it’s on, and never on for baseball', () => {
    expect(sportsOn(undefined).size).toBe(0)
    expect(sportsOn('').size).toBe(0)
    expect([...sportsOn('basketball, football,baseball')]).toEqual([
      'basketball',
      'football',
    ])
  })
})
