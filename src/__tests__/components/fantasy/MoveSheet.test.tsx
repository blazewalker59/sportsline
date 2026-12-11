import { describe, expect, it } from 'vitest'
import type { FantasyMove } from '@/lib/fantasy/moves'
import { outcomeText } from '@/components/fantasy/MoveSheet'

const move = (over: Partial<FantasyMove>): FantasyMove => ({
  id: 'm',
  kind: 'claim',
  add: { espnId: 2, name: 'Bub Carrington' },
  drop: null,
  bid: 3,
  status: 'pending',
  reason: null,
  createdAt: 'x',
  updatedAt: 'x',
  ...over,
})

describe('outcomeText', () => {
  it('says what came of a move', () => {
    expect(outcomeText(move({}))).toContain('waits for the league’s waivers')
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
})
