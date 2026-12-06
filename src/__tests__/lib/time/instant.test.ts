import { describe, expect, it } from 'vitest'
import { canonicalStart, compareStarts } from '@/lib/time/instant'

describe('start times', () => {
  it('stores one form: RFC 3339, UTC, to the second', () => {
    for (const form of [
      '2026-10-08T18:00Z',
      '2026-10-08T18:00:00Z',
      '2026-10-08T18:00:00.000Z',
      '2026-10-08T14:00:00-04:00',
    ])
      expect(canonicalStart(form), form).toBe('2026-10-08T18:00:00Z')
    expect(canonicalStart('2026-10-08T18:00:59.999Z')).toBe(
      '2026-10-08T18:00:59Z',
    )
    expect(canonicalStart('TBD')).toBe('TBD')
  })

  it('sorts by time, not text', () => {
    // As text, '…18:00:30Z' < '…18:00Z' (':' < 'Z'), and '…18:00Z' sorts
    // after '…18:00:59.000Z'.
    const starts = [
      '2026-10-08T18:01Z',
      '2026-10-08T18:00Z',
      '2026-10-08T18:00:30Z',
      '2026-10-08T17:59:59.500Z',
      'TBD',
      '2026-10-08T14:00:15-04:00',
    ]
    expect([...starts].sort(compareStarts)).toEqual([
      '2026-10-08T17:59:59.500Z',
      '2026-10-08T18:00Z',
      '2026-10-08T14:00:15-04:00',
      '2026-10-08T18:00:30Z',
      '2026-10-08T18:01Z',
      'TBD',
    ])
  })
})
