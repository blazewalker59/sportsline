import { describe, expect, it } from 'vitest'
import { legState, legStatus } from '@/lib/kalshi/legState'

describe('where a Leg stands', () => {
  it.each([
    ['yes', 'yes', 'won'],
    ['no', 'yes', 'lost'],
    ['yes', 'no', 'lost'],
    ['no', 'no', 'won'],
    ['yes', 'scalar', 'between'],
    ['no', 'scalar', 'between'],
    ['yes', null, 'pending'],
    ['yes', '', 'pending'],
    ['yes', undefined, 'pending'],
  ] as const)('held %s, settled %s: %s', (side, result, state) => {
    expect(legState(side, result)).toBe(state)
    expect(legStatus(side, result)).toEqual(
      state === 'between'
        ? { status: 'pending', settled: 'between' }
        : { status: state },
    )
  })
})
