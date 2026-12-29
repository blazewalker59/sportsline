/**
 * What a Prediction came to when some or all of it was sold before its
 * market settled. Pure.
 *
 * Kalshi records selling one side as buying the other: selling 10 YES at
 * 40¢ is 10 NO bought at 60¢. A fill's `outcome_side` says so, and a
 * settlement lists both counts and both costs. A YES and a NO together
 * always pay $1, so counting each side's contracts at what the market
 * settled at gives the exact profit, however it was traded:
 *
 *   yes × value + no × (1 − value) − both costs − fees
 *
 * With as many NO as YES (sold in full), the value drops out.
 */

import { dollars } from './markets'
import type { KalshiFill } from './client'

/** Contracts of one side ever bought, and what they cost before fees. */
export interface Bought {
  count: number
  cost: number
}

export interface Ledger {
  yes: Bought
  no: Bought
  fees: number
  /** The side first bought: whose sale the other side is. */
  first: 'yes' | 'no'
  firstAt: string
  lastAt: string
}

/** Counts are to the hundredth of a contract. */
const SAME_COUNT = 0.005
/** Costs are added up from fills to the millionth of a dollar. */
const SAME_DOLLARS = 0.02

const round = (n: number) => Math.round(n * 1_000_000) / 1_000_000

/** Fills added up by market. One that can't be read leaves its market out. */
export function ledgers(fills: ReadonlyArray<KalshiFill>): Map<string, Ledger> {
  const out = new Map<string, Ledger>()
  const unreadable = new Set<string>()
  const seen = new Set<string>()
  const inOrder = [...fills].sort((a, b) =>
    (a.created_time ?? '').localeCompare(b.created_time ?? ''),
  )
  for (const f of inOrder) {
    const ticker = f.ticker ?? f.market_ticker
    if (!ticker) continue
    // One moving to the archive can be in both lists.
    const id = f.fill_id ?? f.trade_id
    if (id && seen.has(id)) continue
    if (id) seen.add(id)
    const side = sideOf(f)
    const count = Number(f.count_fp)
    const price = Number(
      side === 'no' ? f.no_price_dollars : f.yes_price_dollars,
    )
    const fee = Number(f.fee_cost ?? 0)
    if (
      !side ||
      !f.created_time ||
      !(count > 0) ||
      !(price >= 0 && price <= 1) ||
      !Number.isFinite(fee)
    ) {
      unreadable.add(ticker)
      continue
    }
    const l = out.get(ticker) ?? {
      yes: { count: 0, cost: 0 },
      no: { count: 0, cost: 0 },
      fees: 0,
      first: side,
      firstAt: f.created_time,
      lastAt: f.created_time,
    }
    l[side].count += count
    l[side].cost += count * price
    l.fees += fee
    l.lastAt = f.created_time
    out.set(ticker, l)
  }
  for (const ticker of unreadable) out.delete(ticker)
  return out
}

/** The side a fill bought: selling YES is buying NO. */
function sideOf(f: KalshiFill): 'yes' | 'no' | null {
  if (f.outcome_side === 'yes' || f.outcome_side === 'no') return f.outcome_side
  // Its fields before `outcome_side`.
  if (f.side !== 'yes' && f.side !== 'no') return null
  if (f.action === 'buy') return f.side
  if (f.action === 'sell') return f.side === 'yes' ? 'no' : 'yes'
  return null
}

/** Contracts of the side held that were sold. */
export const soldOf = (l: Pick<Ledger, 'yes' | 'no'>) =>
  Math.min(l.yes.count, l.no.count)

/** Nothing was left to settle. */
export const soldOut = (l: Pick<Ledger, 'yes' | 'no'>) =>
  l.yes.count > 0 && Math.abs(l.yes.count - l.no.count) < SAME_COUNT

export interface Outcome {
  side: 'yes' | 'no'
  /** Bought of that side, and what they cost before fees. */
  contracts: number
  cost: number
  sold: number
  /** What came back, before fees: the sales, and any settlement. */
  payout: number
  pnl: number
}

/**
 * What it came to. `value` is what a YES contract settled at; null is only
 * all right for one sold out. `held`: the side to call theirs then.
 */
export function outcomeOf(
  l: Pick<Ledger, 'yes' | 'no' | 'fees'>,
  value: number | null,
  held: 'yes' | 'no',
): Outcome | null {
  const out = soldOut(l)
  if (value === null && !out) return null
  const v = value ?? 0
  const side = out ? held : l.yes.count > l.no.count ? 'yes' : 'no'
  const back = out ? l.yes.count : l.yes.count * v + l.no.count * (1 - v)
  const pnl = back - l.yes.cost - l.no.cost - l.fees
  return {
    side,
    contracts: round(l[side].count),
    cost: round(l[side].cost),
    sold: round(soldOf(l)),
    payout: round(pnl + l[side].cost + l.fees),
    pnl: round(pnl),
  }
}

/**
 * Do the fills account for a settled Prediction as it's stored? Its count,
 * its cost (of both sides as Kalshi's settlement has it, or of the one
 * held) and its fees must all agree, or nothing about it is changed.
 */
export function agrees(
  l: Ledger,
  p: {
    contracts: number
    cost: number
    payout: number | null
    pnl: number | null
  },
): boolean {
  if (p.payout === null || p.pnl === null) return false
  const near = (a: number, b: number) => Math.abs(a - b) < SAME_DOLLARS
  const held = l.yes.count > l.no.count ? l.yes : l.no
  return (
    Math.abs(Math.max(l.yes.count, l.no.count) - p.contracts) < 0.02 &&
    (near(l.yes.cost + l.no.cost, p.cost) ||
      near(held.cost, p.cost) ||
      (soldOut(l) && near(l.yes.cost, p.cost))) &&
    near(p.payout - p.cost - p.pnl, l.fees)
  )
}

/** A settlement's two sides, as a ledger has them. */
export function settledSides(s: {
  yes_count_fp?: string
  no_count_fp?: string
  yes_total_cost_dollars?: string
  no_total_cost_dollars?: string
  fee_cost?: string
}): Pick<Ledger, 'yes' | 'no' | 'fees'> {
  return {
    yes: {
      count: dollars(s.yes_count_fp),
      cost: dollars(s.yes_total_cost_dollars),
    },
    no: {
      count: dollars(s.no_count_fp),
      cost: dollars(s.no_total_cost_dollars),
    },
    fees: dollars(s.fee_cost),
  }
}
