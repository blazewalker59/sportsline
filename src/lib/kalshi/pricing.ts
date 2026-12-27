/**
 * What a Prediction's market is worth now (CONTEXT.md, "Odds"). Pure.
 *
 * A single market trades on a book: its chance is the bid/ask midpoint.
 * A Combo's market has no real book (Kalshi shows a $1 ask over a $0 or
 * token $0.0001 bid), so its chance is its Legs' chances multiplied, a won
 * Leg counting 1 and a lost one 0: the way Kalshi prices a Combo's
 * cash-out. Without priced Legs, a market's last trade stands in.
 */

export interface Book {
  yesBid: number | null
  yesAsk: number | null
  lastPrice: number | null
  /** What a YES contract settled at (0–1), once it has. */
  settlementValue?: number | null
}

/** No resting orders on either side: Kalshi's $0 bid / $1 ask. */
const isEmptyBook = (b: Book) => (b.yesBid ?? 0) <= 0 && (b.yesAsk ?? 1) >= 1

/**
 * A market's YES chance (0–1): what it settled at once it has, which can be
 * in between (a Player who never played), else its book, else its last trade.
 */
export function bookChance(b: Book): number | null {
  if (b.settlementValue != null) return b.settlementValue
  if (!isEmptyBook(b) && b.yesBid !== null && b.yesAsk !== null && b.yesAsk > 0)
    return (b.yesBid + b.yesAsk) / 2
  return b.lastPrice
}

export interface PricedLeg {
  side: 'yes' | 'no'
  /** The Leg market's YES chance now; null if unpriced. */
  yesChance: number | null
  /** 'yes' or 'no' once the Leg market settles. */
  result?: string | null
}

/** A Combo's YES chance: every Leg going its way, multiplied. */
export function comboChance(legs: ReadonlyArray<PricedLeg>): number | null {
  if (legs.length === 0) return null
  let chance = 1
  for (const l of legs) {
    if (l.result === 'yes' || l.result === 'no') {
      if (l.result !== l.side) return 0
      continue
    }
    if (l.yesChance === null) return null
    chance *= l.side === 'yes' ? l.yesChance : 1 - l.yesChance
  }
  return chance
}

/**
 * A Prediction's YES chance: a Combo's from its Legs (its own book is never
 * real), else its last trade; a single's from its book.
 */
export function predictionYesChance(
  kind: 'single' | 'combo',
  own: Book | undefined,
  legs: ReadonlyArray<PricedLeg>,
): number | null {
  if (kind === 'combo') return comboChance(legs) ?? own?.lastPrice ?? null
  return own ? bookChance(own) : null
}

/**
 * The most a position can still pay (dollars). A winning contract pays $1,
 * but a Combo pays only a share of that once a Leg settles in between, and
 * nothing once one is lost.
 */
export function maxPayout(
  side: 'yes' | 'no',
  contracts: number,
  own: Book | undefined,
  legs: ReadonlyArray<PricedLeg & { settlementValue?: number | null }>,
): number {
  if (own?.settlementValue != null)
    return (
      contracts *
      (side === 'yes' ? own.settlementValue : 1 - own.settlementValue)
    )
  // The highest and lowest a YES contract can still settle at.
  let high = 1
  let low = 1
  for (const l of legs) {
    if (l.result === 'yes' || l.result === 'no') {
      if (l.result !== l.side) high = low = 0
    } else if (l.settlementValue != null) {
      const share = l.side === 'yes' ? l.settlementValue : 1 - l.settlementValue
      high *= share
      low *= share
    } else low = 0
  }
  if (legs.length === 0) low = 0
  return contracts * (side === 'yes' ? high : 1 - low)
}

/**
 * What the position would sell for now (dollars): a single at the bid on
 * its book, a Combo (or a single with no book) at its value from the
 * chance. A Combo's own bid is never its cash-out.
 */
export function positionValue(
  kind: 'single' | 'combo',
  side: 'yes' | 'no',
  contracts: number,
  own: Book | undefined,
  yesChance: number | null,
): number | null {
  if (kind === 'single' && own && !isEmptyBook(own)) {
    const sell =
      side === 'yes' ? own.yesBid : own.yesAsk !== null ? 1 - own.yesAsk : null
    if (sell !== null) return contracts * sell
  }
  if (yesChance === null) return null
  return contracts * (side === 'yes' ? yesChance : 1 - yesChance)
}
