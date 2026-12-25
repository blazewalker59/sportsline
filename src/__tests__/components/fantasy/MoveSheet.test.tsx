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
    const add = { kind: 'add', bid: null, status: 'done' } as const
    const al = { espnId: 3, name: 'Al' }
    expect(outcomeText(move(add))).toBe('Added')
    expect(outcomeText(move({ ...add, drop: al }))).toBe('Added & dropped')
    expect(
      outcomeText(move({ ...add, kind: 'drop', add: null, drop: al })),
    ).toBe('Dropped')
  })
})
