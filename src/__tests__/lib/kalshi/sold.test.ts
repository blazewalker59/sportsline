import { describe, expect, it } from 'vitest'
import type { KalshiFill } from '@/lib/kalshi/client'
import { ledgers, outcomeOf, soldOf, soldOut } from '@/lib/kalshi/sold'

let n = 0
const fill = (over: KalshiFill): KalshiFill => ({
  fill_id: `f${n++}`,
  ticker: 'T',
  count_fp: '10.00',
  yes_price_dollars: '0.3000',
  no_price_dollars: '0.7000',
  fee_cost: '0.0100',
  created_time: '2026-10-02T00:00:00Z',
  ...over,
})

describe('fills added up', () => {
  it('reads a sale of YES as NO bought, from the new field or the old ones', () => {
    for (const sale of [
      { outcome_side: 'no' },
      { action: 'sell', side: 'yes' },
    ]) {
      const l = ledgers([
        fill({ outcome_side: 'yes' }),
        fill({ ...sale, count_fp: '4', created_time: '2026-10-02T01:00:00Z' }),
      ]).get('T')!
      expect(l).toMatchObject({ first: 'yes', no: { count: 4 } })
      expect(l.no.cost).toBeCloseTo(2.8)
      expect(soldOf(l)).toBe(4)
      expect(soldOut(l)).toBe(false)
    }
  })

  it('counts one in both the recent and archived lists once', () => {
    const f = fill({ outcome_side: 'yes' })
    expect(ledgers([f, { ...f }]).get('T')!.yes.count).toBe(10)
  })

  it('leaves out a market with a fill it can’t read, never guessing', () => {
    for (const bad of [
      { outcome_side: undefined },
      { count_fp: undefined },
      { yes_price_dollars: undefined },
      { created_time: undefined },
    ])
      expect(
        ledgers([
          fill({ outcome_side: 'yes' }),
          fill({ outcome_side: 'yes', ...bad }),
        ]).size,
      ).toBe(0)
  })
})

describe('what it came to', () => {
  const l = (yes: [number, number], no: [number, number], fees = 0) => ({
    yes: { count: yes[0], cost: yes[1] },
    no: { count: no[0], cost: no[1] },
    fees,
  })

  it('is the cash in less the cash out, whichever side was held', () => {
    // Every way to buy, sell and settle, against the plain sum of cash.
    for (const held of ['yes', 'no'] as const)
      for (const value of [0, 0.73, 1])
        for (const sold of [0, 4, 10]) {
          const [paid, got, fees] = [0.3, 0.45, 0.2]
          const worth = held === 'yes' ? value : 1 - value
          const cash = -10 * paid + sold * got + (10 - sold) * worth - fees
          const bought: [number, number] = [10, 10 * paid]
          const sale: [number, number] = [sold, sold * (1 - got)]
          const o = outcomeOf(
            held === 'yes' ? l(bought, sale, fees) : l(sale, bought, fees),
            value,
            held,
          )!
          expect(o.pnl).toBeCloseTo(cash)
          expect(o).toMatchObject({ side: held, contracts: 10, sold })
          expect(o.cost).toBeCloseTo(3)
          expect(o.payout - o.cost - fees).toBeCloseTo(o.pnl)
        }
  })

  it('needs no result once sold in full, and waits for one otherwise', () => {
    expect(outcomeOf(l([10, 3], [10, 5]), null, 'yes')?.pnl).toBeCloseTo(2)
    expect(outcomeOf(l([10, 3], [4, 2]), null, 'yes')).toBeNull()
  })
})
