/** Settlement math for Kalshi results. Pure. */

import { dollars } from './markets'
import type { KalshiMarket, KalshiSettlement } from './client'

type Result = 'won' | 'lost' | 'void'

/**
 * How a settlement went for the side held. The settlement's own word is
 * asked first, then its market's: Kalshi has settled losing Combos without
 * a yes or no of their own. `void` is a market that settled in between
 * ("scalar": a Player who never played, and any Combo with that Leg).
 */
export function resultOf(
  s: Pick<KalshiSettlement, 'market_result'>,
  m: Pick<KalshiMarket, 'result'>,
  side: 'yes' | 'no',
): Result {
  const result = [s.market_result, m.result].find(
    (r) => r === 'yes' || r === 'no',
  )
  return result ? (result === side ? 'won' : 'lost') : 'void'
}

/** What one YES contract paid, in dollars; null when Kalshi hasn't said. */
export function yesValue(
  s: Pick<KalshiSettlement, 'value' | 'value_dollars'>,
  m: Pick<KalshiMarket, 'settlement_value_dollars'>,
): number | null {
  const said = s.value_dollars ?? m.settlement_value_dollars
  if (said != null && said !== '' && Number.isFinite(Number(said)))
    return Number(said)
  return typeof s.value === 'number' ? s.value / 100 : null
}

/**
 * What a settlement paid, in dollars. Kalshi's revenue when it reports any;
 * it has been seen as 0 on Combos that paid, so then a win pays its winning
 * contracts at $1 each (or the market's per-contract value), and one that
 * settled in between pays its value. Null when that can't be known yet.
 */
export function payoutOf(
  s: Pick<
    KalshiSettlement,
    | 'revenue'
    | 'revenue_dollars'
    | 'value'
    | 'value_dollars'
    | 'yes_count_fp'
    | 'no_count_fp'
  >,
  side: 'yes' | 'no',
  result: Result,
  m: Pick<KalshiMarket, 'settlement_value_dollars'> = {},
): number | null {
  const revenue = dollars(s.revenue_dollars) || (s.revenue ?? 0) / 100
  if (revenue > 0 || result === 'lost') return revenue
  if (result === 'void') {
    const value = yesValue(s, m)
    if (value === null) return null
    const paid =
      dollars(s.yes_count_fp) * value + dollars(s.no_count_fp) * (1 - value)
    // To the hundredth of a cent, as Kalshi pays.
    return Math.round(paid * 10_000) / 10_000
  }
  const winning = dollars(side === 'yes' ? s.yes_count_fp : s.no_count_fp)
  const perContract =
    typeof s.value === 'number' && s.value > 0 ? s.value / 100 : 1
  return winning * perContract
}
