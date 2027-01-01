/**
 * Odds over time: every watched market's latest prices, a point of history
 * a minute for each Prediction, and pruning what no one watches. Server
 * only.
 */

import { and, eq, not } from 'drizzle-orm'
import { markets as fetchMarkets } from './client'
import {
  MARKET_PRICES,
  dollars,
  rememberMarkets,
  settlementOf,
} from './markets'
import { loadMarketReader } from './portfolio'
import { bookChance, predictionYesChance } from './pricing'
import type { KalshiMarket } from './client'
import type { CloudflareEnv } from '@/lib/db'
import { dbFromD1 } from '@/lib/db'
import {
  kalshiMarkets,
  kalshiPrices,
  predictionLegs,
  predictions,
} from '@/lib/db/schema'
import { sealer } from '@/lib/sealed/keys'

/**
 * Latest prices for every market an open Prediction depends on, plus a
 * point of history a minute for each Prediction's own market. Each
 * Viewer's markets are read with their own key where they gave one (see
 * portfolio.ts). A Viewer
 * whose markets couldn't be read gets no point (the stored prices are old,
 * not what it's worth now), and it throws once the others are done.
 */
export async function refreshPrices(
  env: Pick<
    CloudflareEnv,
    | 'DB'
    | 'KALSHI_ENCRYPTION_KEY'
    | 'CANONICAL_HOST'
    | 'OWNER_EMAILS'
    | 'ADMIN_EMAILS'
  >,
  /** Only this Viewer's (their ViewerSync); every Viewer's when unset. */
  viewerId?: string,
): Promise<number> {
  const db = dbFromD1(env.DB)
  const s = await sealer(db, viewerId ?? 'everyone')
  const openRows = await db
    .select({
      marketTicker: predictions.marketTicker,
      id: predictions.id,
      viewerId: predictions.viewerId,
      kind: predictions.kind,
    })
    .from(predictions)
    .where(
      and(
        eq(predictions.status, 'open'),
        viewerId ? eq(predictions.viewerId, viewerId) : undefined,
      ),
    )
  if (openRows.length === 0) return 0
  const open = openRows.map((row) => {
    const { marketTicker: ticker, ...p } = s.open(predictions, row)
    return { ticker, ...p }
  })
  // In parts: D1 binds at most 100 parameters.
  const legs: Array<{
    ticker: string
    predictionId: string
    side: 'yes' | 'no'
  }> = []
  for (let i = 0; i < open.length; i += 80) {
    legs.push(
      ...(
        await db
          .select()
          .from(predictionLegs)
          .where(
            s.any(
              predictionLegs.predictionId,
              open.slice(i, i + 80).map((o) => o.id),
            ),
          )
      ).map((row) => {
        const l = s.open(predictionLegs, row)
        return {
          ticker: l.marketTicker,
          predictionId: l.predictionId,
          side: l.side,
        }
      }),
    )
  }
  const at = new Date().toISOString().slice(0, 16)
  const own = new Set(open.map((o) => o.ticker))
  const done = new Set<string>()
  /** Viewers whose markets were all just read. */
  const fresh = new Set<string>()
  const failures: Array<unknown> = []
  let count = 0
  for (const owner of new Set(open.map((o) => o.viewerId))) {
    const ids = new Set(
      open.filter((o) => o.viewerId === owner).map((o) => o.id),
    )
    const tickers = [
      ...new Set([
        ...open.filter((o) => ids.has(o.id)).map((o) => o.ticker),
        ...legs.filter((l) => ids.has(l.predictionId)).map((l) => l.ticker),
      ]),
    ].filter((t) => !done.has(t))
    if (tickers.length === 0) {
      fresh.add(owner)
      continue
    }
    const account = await loadMarketReader(env, owner).catch(() => null)
    if (!account) continue
    let latest: Array<KalshiMarket>
    try {
      latest = await fetchMarkets(account, tickers)
    } catch (error) {
      failures.push(error)
      continue
    }
    fresh.add(owner)
    await rememberMarkets(db, latest)
    for (const m of latest) done.add(m.ticker)
    count += latest.length
  }
  // A point of history for each Prediction's own market, from everything
  // just stored: a Combo's from its Legs (its own book is empty).
  const tickers = [...new Set([...own, ...legs.map((l) => l.ticker)])]
  const stored = new Map(
    (
      await db
        .select(MARKET_PRICES)
        .from(kalshiMarkets)
        .where(s.any(kalshiMarkets.ticker, tickers))
    ).map((row) => {
      const m = s.open(kalshiMarkets, row)
      return [m.ticker, m]
    }),
  )
  const points = new Map<string, number>()
  for (const o of open) {
    if (!fresh.has(o.viewerId)) continue
    const chance = predictionYesChance(
      o.kind,
      stored.get(o.ticker),
      legs
        .filter((l) => l.predictionId === o.id)
        .map((l) => {
          const m = stored.get(l.ticker)
          return {
            side: l.side,
            yesChance: m ? bookChance(m) : null,
            result: m?.result,
          }
        }),
    )
    if (chance !== null) points.set(o.ticker, chance)
  }
  const rows = [...points].map(([ticker, chance]) => ({ ticker, at, chance }))
  for (let i = 0; i < rows.length; i += 30) {
    await db
      .insert(kalshiPrices)
      .values(s.rows(kalshiPrices, rows.slice(i, i + 30)))
      .onConflictDoNothing()
  }
  if (failures.length > 0) throw failures[0]
  return count
}

/** A market's YES chance (0–1) as Kalshi reports it (see pricing.ts). */
export function chanceOf(m: KalshiMarket): number | null {
  return bookChance({
    yesBid: m.yes_bid_dollars ? dollars(m.yes_bid_dollars) : null,
    yesAsk: m.yes_ask_dollars ? dollars(m.yes_ask_dollars) : null,
    lastPrice: m.last_price_dollars ? dollars(m.last_price_dollars) : null,
    settlementValue: settlementOf(m),
  })
}

/** Drop price history for markets no Prediction, open or over, is on. */
export async function pruneHistory(
  env: Pick<CloudflareEnv, 'DB'>,
): Promise<void> {
  const db = dbFromD1(env.DB)
  const s = await sealer(db, 'everyone')
  const watched = s
    .opened(
      predictions,
      await db
        .select({
          id: predictions.id,
          viewerId: predictions.viewerId,
          marketTicker: predictions.marketTicker,
        })
        .from(predictions),
    )
    .map((p) => p.marketTicker)
  await db
    .delete(kalshiPrices)
    .where(not(s.any(kalshiPrices.ticker, [...new Set(watched)])))
}
