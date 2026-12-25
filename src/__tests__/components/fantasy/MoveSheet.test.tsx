import { describe, expect, it } from 'vitest'
import type { FantasyMove } from '@/lib/fantasy/moves'
import { outcomeText } from '@/components/fantasy/MoveSheet'

const move = (over: Partial<FantasyMove>): FantasyMove => ({
  id: 'm',
  kind: 'claim',
  add: { espnId: 2, name: 'Bub Carrington' },
  drop: null,
  bid: 3,
  landsOn: null,
  status: 'pending',
  reason: null,
  createdAt: 'x',
  updatedAt: 'x',
  ...over,
})

describe('outcomeText', () => {
  it('says what came of a move', () => {
    expect(outcomeText(move({}))).toContain('Waiting on waivers')
    expect(
      outcomeText(move({ status: 'refused', reason: 'Roster full' })),
    ).toBe('ESPN didn’t make it: Roster full')
    expect(outcomeText(move({ status: 'unknown' }))).toContain(
      'It may have gone through',
    )
    expect(outcomeText(move({ kind: 'add', bid: null, status: 'done' }))).toBe(
      'Done: Add Bub Carrington.',
    )
  })

  it('gives the day only when it isn’t today', () => {
    const lands = { period: 68, date: '2026-12-26', isNow: false }
    const add = { kind: 'add', bid: null, status: 'done' } as const
    expect(outcomeText(move({ ...add, landsOn: lands }))).toBe(
      'Done: Add Bub Carrington. In Sat.',
    )
    expect(
      outcomeText(move({ ...add, landsOn: { ...lands, isNow: true } })),
    ).toBe('Done: Add Bub Carrington.')
    expect(
      outcomeText(
        move({
          ...add,
          kind: 'drop',
          drop: { espnId: 3, name: 'Al' },
          add: null,
          landsOn: lands,
        }),
      ),
    ).toBe('Done: Drop Al. Out Sat.')
  })
})
