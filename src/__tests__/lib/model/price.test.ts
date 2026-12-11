import { describe, expect, it } from 'vitest'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/vitest'
import { formatPrice, maxCentsFor, payoutMultiplier } from '@/lib/model/price'

describe('payout multipliers', () => {
  it("are what $1 pays back after Kalshi's fee", () => {
    // 54¢ + 2¢ fee = 56¢ for $1.
    expect(payoutMultiplier(0.54)).toBe(1.79)
    // 20¢ + 2¢ (ceil 1.12¢) = 22¢.
    expect(payoutMultiplier(0.2)).toBe(4.55)
    // 99¢ + 1¢ = $1: you only get your money back.
    expect(payoutMultiplier(0.99)).toBe(1)
  })

  it('format as the Viewer chose', () => {
    expect(formatPrice(0.54, 'cents')).toBe('54¢')
    expect(formatPrice(0.54, 'multiplier')).toBe('1.79x')
    expect(formatPrice(0.5, 'multiplier')).toBe('1.92x')
  })

  it('turn back into the most a contract may cost', () => {
    // A price shown as 1.79x is one "at least 1.79x" takes.
    expect(maxCentsFor(1.79)).toBe(54)
    expect(maxCentsFor(500)).toBeNull()
  })

  propTest(
    'a price shown as a multiplier turns back into the highest price showing it',
    property(gen.int({ min: 1, max: 99 }), (cents, cx) => {
      const shown = payoutMultiplier(cents / 100)
      const max = maxCentsFor(shown)
      cx.collect(max === cents ? 'exact' : 'shared multiplier')
      expect(max, 'some price pays it').not.toBeNull()
      expect(max!, 'at least the price itself').toBeGreaterThanOrEqual(cents)
      expect(payoutMultiplier(max! / 100), 'same multiplier').toBe(shown)
      if (max! < 99)
        expect(
          payoutMultiplier((max! + 1) / 100),
          'one cent more pays less',
        ).toBeLessThan(shown)
      if (cents < 99)
        expect(
          payoutMultiplier((cents + 1) / 100),
          'cheaper never pays less',
        ).toBeLessThanOrEqual(shown)
      for (const display of ['cents', 'multiplier'] as const)
        expect(
          formatPrice(cents / 100, display),
          `formats as ${display}`,
        ).toMatch(display === 'cents' ? /^\d{1,2}¢$/ : /^\d+\.\d\dx$/)
    }),
  )
})
