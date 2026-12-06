import { describe, expect, it } from 'vitest'
import { plural, pluralize } from '@/lib/plural'

describe('plural', () => {
  it('says one thing for exactly one, many otherwise', () => {
    expect(pluralize(1, 'contract')).toBe('1 contract')
    expect(pluralize(0, 'contract')).toBe('0 contracts')
    expect(pluralize(2, 'game')).toBe('2 games')
    expect(pluralize(1.5, 'contract')).toBe('1.5 contracts')
    expect(pluralize(1, 'big play')).toBe('1 big play')
    expect(plural(1, 'pitch', 'pitches')).toBe('pitch')
    expect(plural(3, 'pitch', 'pitches')).toBe('pitches')
  })
})
