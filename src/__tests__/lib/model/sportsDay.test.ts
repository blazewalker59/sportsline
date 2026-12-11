import { describe, expect, it } from 'vitest'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/vitest'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'

describe('sportsDayOf', () => {
  it('counts a late West Coast game toward the evening it started', () => {
    // 1:30am ET on Oct 2 is still the Oct 1 Sports Day.
    expect(sportsDayOf(new Date('2026-10-02T05:30:00Z'))).toBe('2026-10-01')
  })

  it('rolls over at 6am Eastern', () => {
    expect(sportsDayOf(new Date('2026-10-02T09:59:00Z'))).toBe('2026-10-01')
    expect(sportsDayOf(new Date('2026-10-02T10:00:00Z'))).toBe('2026-10-02')
  })

  it('follows Eastern standard time in winter', () => {
    expect(sportsDayOf(new Date('2026-12-02T10:59:00Z'))).toBe('2026-12-01')
    expect(sportsDayOf(new Date('2026-12-02T11:00:00Z'))).toBe('2026-12-02')
  })
})

// Days and instants near the edges that matter: DST changes in New York,
// month and year ends, a leap day.
const EDGE_DAYS = [
  '2026-03-08',
  '2026-11-01',
  '2026-12-31',
  '2028-02-29',
  '2027-03-14',
  '2026-09-30',
] as const

describe('shiftSportsDay', () => {
  it('moves across month boundaries', () => {
    expect(shiftSportsDay('2026-10-01', -1)).toBe('2026-09-30')
  })

  propTest(
    'shifting there and back is the same day, and steps add up',
    property(
      gen.constantFrom(...EDGE_DAYS),
      gen.int({ min: -400, max: 400 }),
      gen.int({ min: -3, max: 3 }),
      (day, n, m, cx) => {
        cx.collect(Math.abs(n) > 31 ? 'months away' : 'within a month')
        const there = shiftSportsDay(day, n)
        expect(there, 'a calendar day').toMatch(/^\d{4}-\d{2}-\d{2}$/)
        expect(shiftSportsDay(there, -n), 'round trip').toBe(day)
        expect(shiftSportsDay(shiftSportsDay(day, n), m), 'steps add').toBe(
          shiftSportsDay(day, n + m),
        )
        expect(Math.sign(there.localeCompare(day)), 'direction').toBe(
          Math.sign(n),
        )
      },
    ),
  )
})

describe('sportsDayOf, at any instant', () => {
  propTest(
    'never goes back in time, and rolls over at most once in under 23 hours',
    property(
      gen.constantFrom(...EDGE_DAYS),
      gen.int({ min: -48 * 4, max: 48 * 4 }),
      // The spring-forward Sports Day is 23 hours long, so a day's step can
      // see two rollovers; anything shorter sees at most one.
      gen.int({ min: 0, max: 23 * 4 - 1 }),
      (day, offset, step, cx) => {
        const t = Date.parse(`${day}T06:00:00Z`) + offset * 15 * 60_000
        const a = sportsDayOf(new Date(t))
        const b = sportsDayOf(new Date(t + step * 15 * 60_000))
        cx.collect(a === b ? 'same day' : 'rolled over')
        expect(b >= a, 'monotone').toBe(true)
        expect(
          b === a || b === shiftSportsDay(a, 1),
          'at most one rollover',
        ).toBe(true)
      },
    ),
  )
})
