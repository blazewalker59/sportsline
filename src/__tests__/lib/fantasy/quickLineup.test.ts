/** What Quick lineup and Lineup guard show, and a Sleeper Lineup's guard. */

import { describe, expect, it } from 'vitest'
import { caseLineup } from '../../helpers/lineupCases'
import type { CaseMan } from '../../helpers/lineupCases'
import type { LineupPlayer } from '@/lib/fantasy/matchup'
import { lineupGuard } from '@/lib/fantasy/guard'
import { aSlot, leftText, quickPlan } from '@/lib/fantasy/quickLineup'
import { sleeperLineup } from '@/lib/fantasy/sleeper/lineup'

const NOW = Date.parse('2027-01-08T23:49:00Z')
const T730 = Date.parse('2027-01-09T00:30:00Z')
const man = (
  id: number,
  name: string,
  slot: number,
  to: Array<number>,
  over: Partial<CaseMan> = {},
): CaseMan => ({
  id,
  name,
  slot,
  to,
  games: [{ startsAt: T730, tbd: false }],
  average: 30,
  ...over,
})
const plan = (rows: Array<CaseMan>) =>
  quickPlan(caseLineup({ rows, owned: [] }).lineup, new Map(), NOW)

describe('Quick lineup', () => {
  it('says who goes where, for whom, and who is still open', () => {
    const p = plan([
      man(1, 'Devin Booker', 1, [12], { injury: 'OUT' }),
      man(2, 'Evan Mobley', 3, [4, 12]),
      man(3, 'Karl-Anthony Towns', 4, [12], { injury: 'OUT' }),
      man(4, 'Jaden McDaniels', 6, [12], { injury: 'OUT' }),
      man(5, 'Tyrese Maxey', 12, [1]),
      man(6, 'Scottie Barnes', 12, [3]),
    ])
    const said = p.lines
      .filter((l) => l.takes)
      .map((l) => [l.player.name, l.from, l.to, l.takes!.name])
    expect(said).toEqual([
      ['Tyrese Maxey', 'BN', 'SG', 'Devin Booker'],
      ['Scottie Barnes', 'BN', 'PF', 'Evan Mobley'],
      ['Evan Mobley', 'PF', 'C', 'Karl-Anthony Towns'],
    ])
    expect(p.open.map((o) => [o.player.name, o.slot])).toEqual([
      ['Jaden McDaniels', 'F'],
    ])
    expect(p.bench).toEqual([])
    expect(p.playing).toEqual({ was: 1, will: 3 })
    expect(p.locksAt).toBe('2027-01-09T00:30:00.000Z')
  })

  it('says why no one on the bench can', () => {
    const p = plan([
      man(1, 'Devin Booker', 1, [12], { injury: 'OUT' }),
      man(2, 'Austin Reaves', 12, [1], { games: [] }),
      man(3, 'Scottie Barnes', 12, [3]),
      man(4, 'Myles Turner', 12, [1], { injury: 'OUT' }),
      man(5, 'Coby White', 12, [1], { locked: true }),
    ])
    expect(p.lines).toEqual([])
    expect(p.bench.map((b) => [b.player.name, b.why])).toEqual([
      ['Austin Reaves', 'No game'],
      ['Scottie Barnes', 'Not SG'],
      ['Myles Turner', 'Out'],
      ['Coby White', 'Locked'],
    ])
  })

  it('has its words', () => {
    expect(
      ['SG', 'C', 'F', 'FLEX', 'UTIL', 'OF', 'QB', 'RB'].map(aSlot),
    ).toEqual([
      'an SG',
      'a C',
      'an F',
      'a FLEX',
      'a UTIL',
      'an OF',
      'a QB',
      'an RB',
    ])
    expect([1, 41 * 60_000, 3_600_000, 65 * 60_000].map(leftText)).toEqual([
      '1 min',
      '41 min',
      '1 hr',
      '1 hr 5 min',
    ])
  })
})

describe('a Sleeper Lineup', () => {
  const player = (
    id: number,
    name: string,
    slotId: number,
    positionId: number,
    over: Partial<LineupPlayer> = {},
  ): LineupPlayer => ({
    espnId: id,
    sourcePlayerId: String(id),
    name,
    slot: slotId === 20 ? 'Bench' : 'FLEX',
    slotId,
    positionId,
    starter: slotId !== 20,
    points: null,
    projected: 10,
    proTeamId: 1,
    injury: null,
    breakdown: [],
    ...over,
  })
  const schedule = {
    settings: {
      proTeams: [
        {
          id: 1,
          abbrev: 'ATL',
          proGamesByScoringPeriod: {
            '17': [{ date: T730, homeProTeamId: 1, awayProTeamId: 2 }],
          },
        },
        { id: 2, abbrev: 'BUF' },
      ],
    },
  }
  const guard = (lineup: Array<LineupPlayer>, taxi: Array<string> = []) =>
    lineupGuard(
      sleeperLineup({ lineup, taxi, week: 17, schedule, now: NOW }),
      new Map(),
      NOW,
    )
  const out = player(1, 'Bijan Robinson', 23, 2, { injury: 'OUT' })

  it('names who can take a Starter’s place, by position', () => {
    const wr = player(2, 'Drake London', 20, 3)
    const qb = player(3, 'Josh Allen', 20, 1, { projected: 25 })
    expect(guard([out, qb, wr])).toMatchObject({
      period: 17,
      locksAt: '2027-01-09T00:30:00.000Z',
      out: [{ name: 'Bijan Robinson', in: { name: 'Drake London' } }],
    })
    expect(guard([out, qb])!.out[0].in).toBeNull()
    expect(guard([out, wr], ['2'])!.out[0].in).toBeNull()
  })

  it('leaves out a slot it has no name for', () => {
    const odd = player(4, 'Fred Warner', 20, 9, {
      starter: true,
      injury: 'OUT',
    })
    expect(guard([odd])).toBeNull()
  })
})
