import { describe, expect, it } from 'vitest'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/vitest'
import type { AvailablePlayer } from '@/lib/fantasy/freeAgents'
import type { StatColumn } from '@/lib/fantasy/availableView'
import { isPitcher } from '@/lib/fantasy/freeAgents'
import {
  availablePositions,
  availableTables,
  sortedBy,
} from '@/lib/fantasy/availableView'

const player = (over: Partial<AvailablePlayer> = {}): AvailablePlayer => ({
  espnId: 1,
  name: 'Keegan Murray',
  positionId: 3,
  proTeamId: 23,
  teamAbbrev: 'SAC',
  injury: null,
  owned: 64.2,
  ownedChange: 3.1,
  waivers: false,
  projected: null,
  ...over,
})

describe('availablePositions', () => {
  it('names each position, merging those that share a name', () => {
    expect(
      availablePositions('baseball', [
        player({ positionId: 8 }),
        player({ positionId: 1 }),
        player({ positionId: 7 }),
      ]),
    ).toEqual([
      { label: 'SP', ids: [1] },
      { label: 'OF', ids: [7, 8] },
    ])
  })
})

describe('availableTables', () => {
  it('puts minutes first without changing the scored categories or displacing shooting rates', () => {
    const categories = [
      { statId: 19, label: 'FG%', reverse: false },
      { statId: 20, label: 'FT%', reverse: false },
    ]
    const p = player()
    const [table] = availableTables(
      'basketball',
      { order: 'owned', perGame: true, categories, players: [p] },
      [p],
    )
    const span = {
      stats: { 40: 31.2, 13: 7, 14: 14, 15: 0, 16: 0 },
      points: null,
      average: null,
    }
    expect(
      table.columns.slice(0, 5).map((c) => [c.label, c.cell(p, span)]),
    ).toEqual([
      ['MIN', '31.2'],
      ['FG%', '.500'],
      ['FT%', '–'],
      ['FG', '7.0/14.0'],
      ['FT', '0.0/0.0'],
    ])
    expect(categories.map((c) => c.statId)).toEqual([19, 20])
  })

  it('splits baseball into batters and pitchers, each with its columns', () => {
    const tables = availableTables(
      'baseball',
      {
        order: 'owned',
        perGame: false,
        categories: [
          { statId: 5, label: 'HR', reverse: false },
          { statId: 2, label: 'AVG', reverse: false },
          { statId: 47, label: 'ERA', reverse: true },
        ],
        players: [],
      },
      [player({ positionId: 7 }), player({ espnId: 2, positionId: 1 })],
    )
    expect(
      tables.map((t) => [
        t.title,
        t.players.map((p) => p.espnId),
        t.columns.map((c) => c.label),
      ]),
    ).toEqual([
      ['Batters', [1], ['HR', 'H/AB', 'Rost%', '+/−']],
      ['Pitchers', [2], ['ERA', 'Rost%', '+/−']],
    ])
  })
})

describe('availableTables, baseball', () => {
  // Pools as a rule: up to 12 Players over batting and pitching positions.
  propTest(
    'splits the pool in one pass, each side in pool order, as filtering it did',
    property(
      gen.array(gen.int({ min: 0, max: 16 }), { maxLength: 12 }),
      (positions, cx) => {
        const pool = positions.map((positionId, i) =>
          player({ espnId: i + 1, positionId }),
        )
        const tables = availableTables(
          'baseball',
          { order: 'owned', perGame: false, categories: [], players: pool },
          pool,
        )
        cx.collect(`${tables.length} tables`)
        // As it was: each table a filter of the pool, empty ones dropped.
        const battersWere = pool.filter(
          (p) => !isPitcher('baseball', p.positionId),
        )
        const pitchersWere = pool.filter((p) =>
          isPitcher('baseball', p.positionId),
        )
        const want = [
          { title: 'Batters', players: battersWere },
          { title: 'Pitchers', players: pitchersWere },
        ].filter((t) => t.players.length > 0)
        expect(
          tables.map((t) => ({ title: t.title, players: t.players })),
        ).toEqual(want)
        expect(tables.flatMap((t) => t.players).length).toBe(pool.length)
      },
    ),
  )
})

// Sorting as a rule: up to 8 Players with values from a tiny pool (ties and
// missing stats common), any direction.
describe('sortedBy', () => {
  propTest(
    'best first (lowest where lower wins), ties in list order, nothing last',
    property(
      gen.array(gen.option(gen.int({ min: 0, max: 3 })), { maxLength: 8 }),
      gen.bool(),
      gen.bool(),
      (values, reverse, flipped, cx) => {
        const players = values.map((_, i) => player({ espnId: i + 1 }))
        const column: StatColumn = {
          key: 'x',
          label: 'X',
          reverse,
          cell: () => '',
          value: (p) => values[p.espnId - 1] ?? null,
        }
        const lowFirst = reverse !== flipped
        cx.collect(lowFirst ? 'lowest first' : 'highest first')
        const out = sortedBy(players, column, 'season', flipped)
        const ids = out.map((p) => p.espnId)
        expect(
          [...ids].sort((a, b) => a - b),
          'a permutation',
        ).toEqual(players.map((p) => p.espnId))
        const vals = ids.map((id) => values[id - 1] ?? null)
        const firstNull = vals.indexOf(null)
        if (firstNull >= 0)
          expect(
            vals.slice(firstNull).every((v) => v === null),
            'nothing last',
          ).toBe(true)
        for (let k = 1; k < vals.length; k++) {
          const [a, b] = [vals[k - 1], vals[k]]
          if (a === null || b === null) continue
          expect(lowFirst ? a <= b : a >= b, 'in order').toBe(true)
          if (a === b)
            expect(ids[k - 1] < ids[k], 'ties keep list order').toBe(true)
        }
      },
    ),
  )
})
