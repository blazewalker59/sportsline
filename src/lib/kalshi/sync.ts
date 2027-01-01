/**
 * Keeping Viewers' Predictions current (CONTEXT.md, "Prediction"). Server
 * only: run by the Scheduler, and once when a Viewer connects.
 *
 * - syncAccount: the Viewer's open positions and recent settlements become
 *   Predictions (save.ts), each with its Legs matched to our Games, Teams,
 *   Players (matching.ts).
 * - refreshPrices (prices.ts): every watched market's latest prices, and a
 *   point of history a minute for the Predictions themselves.
 */

import { and, desc, eq, isNull, lt, ne, or, sql } from 'drizzle-orm'
import { loadReader } from './portfolio'
import {
  KalshiError,
  market as fetchMarket,
  markets as fetchMarkets,
} from './client'
import { inChunks } from './inChunks'
import { dollars } from './markets'
import { keepEntries } from './recordParts'
import { predictionId, savePrediction } from './save'
import { payoutOf, resultOf, yesValue } from './settlement'
import {
  agrees,
  ledgers,
  outcomeOf,
  settledSides,
  soldOf,
  soldOut,
} from './sold'
import type { BatchItem } from 'drizzle-orm/batch'
import type { Portfolio } from './portfolio'
import type { Sealer } from '@/lib/sealed/sealer'
import type { CloudflareEnv, Database } from '@/lib/db'
import { dbFromD1 } from '@/lib/db'
import {
  kalshiAccounts,
  kalshiMarkets,
  predictionLegs,
  predictions,
} from '@/lib/db/schema'
import { chunk } from '@/lib/live/identity'
import { reportError } from '@/lib/ops/errors'
import { sealer } from '@/lib/sealed/keys'

export { loadAccount } from './account'
export { savePrediction } from './save'
export { payoutOf } from './settlement'
export { chanceOf, pruneHistory, refreshPrices } from './prices'

/** Predictions checked against Kalshi's fills per sync. */
const PER_SYNC = 200
/** A sale's fill can take this long to be listed. */
const FILLS_LAG_MS = 86_400_000
/** New settled Predictions taken per sync (history fills in over runs). */
const SETTLED_PER_RUN = 40
/** Settled Predictions this recent are matched to Games; older aren't. */
const MATCH_SETTLED_MS = 14 * 86_400_000

/** Bring one Viewer's Predictions up to date from their Kalshi account. */
export async function syncAccount(
  env: CloudflareEnv,
  viewerId: string,
): Promise<{ open: number; settled: number }> {
  const db = dbFromD1(env.DB)
  try {
    const reader = await loadReader(env, viewerId)
    if (!reader) return { open: 0, settled: 0 }
    // What they hold comes only from `portfolio`; `account` reads markets.
    const { portfolio, market: account } = reader
    const [{ rows: positions, complete }, settlements] = await Promise.all([
      portfolio.positions(),
      portfolio.settlements(),
    ])
    const held = positions.filter((p) => dollars(p.position_fp) !== 0)
    const sealing = await sealer(db, viewerId)
    const known = new Map(
      (
        await db
          .select({
            viewerId: predictions.viewerId,
            id: predictions.id,
            marketTicker: predictions.marketTicker,
            status: predictions.status,
            side: predictions.side,
            pnl: predictions.pnl,
            settledAt: predictions.settledAt,
            updatedAt: predictions.updatedAt,
            result: predictions.result,
            payout: predictions.payout,
            contracts: predictions.contracts,
            cost: predictions.cost,
          })
          .from(predictions)
          .where(eq(predictions.viewerId, viewerId))
      ).map((row) => {
        const r = sealing.open(predictions, row)
        return [r.marketTicker, r] as const
      }),
    )

    // A rate limit mid-sync stops it here: what's left waits for the next
    // run rather than failing the whole sync. Any other trouble with one
    // Prediction is logged and the rest carry on.
    let limited = false
    const each = async (what: string, save: () => Promise<void>) => {
      if (limited) return false
      try {
        await save()
        return true
      } catch (error) {
        if (error instanceof KalshiError && error.status === 429) {
          limited = true
        } else {
          await reportError(env, 'kalshi', error, {
            viewerId,
            step: 'prediction',
            what,
          })
        }
        return false
      }
    }

    // Open positions.
    const heldMarkets = new Map(
      (
        await fetchMarkets(
          account,
          held.map((p) => p.ticker),
        )
      ).map((m) => [m.ticker, m]),
    )
    for (const p of held) {
      await each(p.ticker, async () => {
        const m =
          heldMarkets.get(p.ticker) ?? (await fetchMarket(account, p.ticker))
        if (!m) return
        const position = dollars(p.position_fp)
        await savePrediction(env, account, db, viewerId, m, {
          side: position > 0 ? 'yes' : 'no',
          contracts: Math.abs(position),
          cost: dollars(p.market_exposure_dollars),
          status: 'open',
        })
      })
    }

    // Settled ones new to us (or that we had as open), a few per run so a
    // long history fills in over several syncs. Only recent ones are
    // matched to Games: old history just keeps its result.
    const fresh = settlements
      .filter((s) => {
        const was = known.get(s.ticker)
        // One sold in full was over already: its market settling changes
        // nothing, once what it came to is known.
        return was?.status === 'closed' && was.pnl !== null
          ? !soldOut(settledSides(s))
          : was?.status !== 'settled'
      })
      .slice(0, SETTLED_PER_RUN)
    const settledMarkets = new Map(
      (
        await fetchMarkets(
          account,
          fresh.map((s) => s.ticker),
        )
      ).map((m) => [m.ticker, m]),
    )
    let settledCount = 0
    for (const s of fresh) {
      const saved = await each(s.ticker, async () => {
        const m =
          settledMarkets.get(s.ticker) ?? (await fetchMarket(account, s.ticker))
        if (!m) return
        const sides = settledSides(s)
        const side: 'yes' | 'no' =
          sides.yes.count >= sides.no.count ? 'yes' : 'no'
        const result = resultOf(s, m, side)
        const settledAt = s.settled_time ?? new Date().toISOString()
        const match = Date.now() - Date.parse(settledAt) < MATCH_SETTLED_MS
        if (soldOf(sides) > 0) {
          // Some or all sold first. Its fills are read below, to confirm it.
          const was = known.get(s.ticker)
          const over = soldOut(sides)
          const came = outcomeOf(
            sides,
            result === 'void'
              ? yesValue(s, m)
              : Number(result === 'won' ? side === 'yes' : side === 'no'),
            was?.side ?? side,
          )
          if (came === null) return
          await savePrediction(env, account, db, viewerId, m, {
            ...came,
            status: over ? 'closed' : 'settled',
            result: over ? null : result,
            settledAt: over ? (was?.settledAt ?? settledAt) : settledAt,
            match,
          })
          return
        }
        const { cost } = sides[side]
        const payout = payoutOf(s, side, result, m)
        // Not known yet: it stays as it was until the next sync, since a
        // settled one isn't read again.
        if (payout === null) return
        await savePrediction(env, account, db, viewerId, m, {
          side,
          contracts: sides[side].count,
          cost,
          status: 'settled',
          result,
          payout,
          pnl: payout - cost - sides.fees,
          sold: 0,
          settledAt,
          match,
        })
      })
      if (saved) settledCount++
    }

    // Wins stored before payoutOf's fallback, with no payout: each winning
    // contract paid $1. The fee is already in their P&L, so it carries.
    for (const r of known.values())
      if (r.status === 'settled' && r.result === 'won' && !r.payout)
        await db
          .update(predictions)
          .set(
            sealing.set(
              predictions,
              { id: r.id },
              {
                payout: r.contracts,
                pnl: (r.pnl ?? -r.cost) + r.contracts,
              },
            ),
          )
          .where(
            and(
              sealing.is(predictions.id, r.id),
              // Not one read again since.
              eq(predictions.updatedAt, r.updatedAt),
            ),
          )

    // Open Predictions no longer held and not settled were sold: closed.
    const stillHeld = new Set(held.map((p) => p.ticker))
    const settledNow = new Set(settlements.map((s) => s.ticker))
    // Part of the list says nothing about what isn't on it.
    const gone = [...known]
      .filter(
        ([ticker, was]) =>
          complete &&
          was.status === 'open' &&
          !stillHeld.has(ticker) &&
          !settledNow.has(ticker),
      )
      .map(([ticker]) => predictionId(viewerId, ticker))
    for (let i = 0; i < gone.length; i += 80) {
      await db
        .update(predictions)
        .set({
          status: 'closed',
          reconciledAt: null,
          updatedAt: new Date().toISOString(),
        })
        .where(sealing.any(predictions.id, gone.slice(i, i + 80)))
    }

    if (!limited) await readFills(env, portfolio, db, viewerId, sealing)

    // Only a copy, for a quicker Record: without it, it's read row by row.
    await keepEntries(db, viewerId).catch((error: unknown) =>
      reportError(env, 'kalshi', error, { viewerId, step: 'record' }),
    )

    await db
      .update(kalshiAccounts)
      .set({
        status: 'ok',
        lastError: limited
          ? 'Kalshi asked us to slow down; the rest syncs shortly.'
          : null,
        syncedAt: new Date().toISOString(),
      })
      .where(eq(kalshiAccounts.viewerId, viewerId))
    return { open: held.length, settled: settledCount }
  } catch (error) {
    await db
      .update(kalshiAccounts)
      .set({
        status: 'error',
        lastError: String(error).slice(0, 300),
        syncedAt: new Date().toISOString(),
      })
      .where(eq(kalshiAccounts.viewerId, viewerId))
    throw error
  }
}

/**
 * What only the fills say, a batch a sync: when each Prediction was really
 * made (first sight is just when we saw it), and what one came to when some
 * or all of it was sold first (sold.ts).
 */
async function readFills(
  env: CloudflareEnv,
  portfolio: Portfolio,
  db: Database,
  viewerId: string,
  s: Sealer,
): Promise<void> {
  const own = eq(predictions.viewerId, viewerId)
  const [undatedRows, overRows] = await Promise.all([
    db
      .select({ id: predictions.id, marketTicker: predictions.marketTicker })
      .from(predictions)
      .where(and(own, isNull(predictions.tradedAt)))
      .limit(PER_SYNC),
    db
      .select()
      .from(predictions)
      .where(
        and(
          own,
          isNull(predictions.reconciledAt),
          ne(predictions.status, 'open'),
        ),
      )
      .orderBy(desc(predictions.settledAt)),
  ])
  const undated = undatedRows.map((r) => {
    const { id, marketTicker } = s.open(predictions, r)
    return { id, ticker: marketTicker }
  })
  const ended = s.opened(predictions, overRows)
  // Neither won nor lost: what its market says it settled at, in between.
  const marketOf = new Map(
    (
      await inChunks(
        ended.flatMap((p) =>
          p.status === 'settled' && p.result !== 'won' && p.result !== 'lost'
            ? [p.marketTicker]
            : [],
        ),
        (part) =>
          db
            .select({
              ticker: kalshiMarkets.ticker,
              result: kalshiMarkets.result,
              settlementValue: kalshiMarkets.settlementValue,
            })
            .from(kalshiMarkets)
            .where(s.any(kalshiMarkets.ticker, part)),
      )
    ).map((row) => {
      const m = s.open(kalshiMarkets, row)
      return [m.ticker, m]
    }),
  )
  const unchecked = ended
    .map((p) => ({
      ...p,
      settlementValue: marketOf.get(p.marketTicker)?.settlementValue ?? null,
    }))
    .filter(
      (p) =>
        p.status !== 'settled' ||
        p.result === 'won' ||
        p.result === 'lost' ||
        // Settled in between, by its market's own word too.
        marketOf.get(p.marketTicker)?.result === 'scalar',
    )
    .slice(0, PER_SYNC)
  if (undated.length === 0 && unchecked.length === 0) return
  const read = await portfolio
    .fills([
      ...undated.map((u) => u.ticker),
      ...unchecked.map((u) => u.marketTicker),
    ])
    .catch(async (error: unknown) => {
      await reportError(env, 'kalshi', error, { viewerId, step: 'fills' })
      return null
    })
  // Couldn't read them: try again next sync, don't guess.
  if (!read) return
  const { fills, asked } = read
  const by = ledgers(fills)
  for (const u of undated.filter((p) => asked.has(p.ticker))) {
    // Not in the fills (older than Kalshi keeps): when it settled, else when
    // we first saw it, so it isn't asked about again.
    await db
      .update(predictions)
      .set({
        tradedAt:
          by.get(u.ticker)?.firstAt ??
          sql`coalesce(${predictions.settledAt}, ${predictions.openedAt})`,
      })
      .where(s.is(predictions.id, u.id))
  }

  const at = new Date().toISOString()
  const unsold: Array<string> = []
  /** Whose fills don't account for them: left exactly as they are. */
  const unexplained: Array<string> = []
  for (const p of unchecked.filter((u) => asked.has(u.marketTicker))) {
    const l = by.get(p.marketTicker)
    const closed = p.status === 'closed'
    if (!l || (closed ? !soldOut(l) : !agrees(l, p))) {
      // A sale just made may not be in the fills yet.
      if (closed && Date.now() - Date.parse(p.updatedAt) < FILLS_LAG_MS)
        continue
      unexplained.push(p.id)
      continue
    }
    if (soldOf(l) === 0) {
      unsold.push(p.id)
      continue
    }
    const over = soldOut(l)
    const came = outcomeOf(
      l,
      p.result === 'void'
        ? p.settlementValue
        : Number((p.result === 'won') === (p.side === 'yes')),
      l.first,
    )
    // Partly sold, and what the rest settled at isn't known.
    if (!came) {
      unexplained.push(p.id)
      continue
    }
    const same = and(
      s.is(predictions.id, p.id),
      isNull(predictions.reconciledAt),
    )
    // A single's one Leg is its own market, on the side held.
    const ownLeg = and(
      s.is(predictionLegs.predictionId, p.id),
      s.is(predictionLegs.marketTicker, p.marketTicker, viewerId),
    )
    const leg = s.maybe(
      predictionLegs,
      await db.select().from(predictionLegs).where(ownLeg).get(),
    )
    await db.batch([
      db
        .update(predictions)
        .set(
          s.set(
            predictions,
            { id: p.id },
            {
              ...came,
              ...(over && {
                status: 'closed' as const,
                result: null,
                settledAt: l.lastAt,
              }),
              reconciledAt: at,
            },
          ),
        )
        .where(same),
      ...(leg && leg.side !== came.side
        ? [
            db
              .update(predictionLegs)
              .set(s.row(predictionLegs, { ...leg, side: came.side }))
              .where(ownLeg),
          ]
        : []),
    ])
  }
  // Each its own statement: no two rows are sealed alike.
  for (const part of chunk(unsold, 50))
    await db.batch(
      part.map((id) =>
        db
          .update(predictions)
          .set(s.set(predictions, { id }, { sold: 0, reconciledAt: at }))
          .where(s.is(predictions.id, id)),
      ) as unknown as [BatchItem<'sqlite'>, ...Array<BatchItem<'sqlite'>>],
    )
  for (const part of chunk(unexplained, 80))
    await db
      .update(predictions)
      .set({ reconciledAt: at })
      .where(s.any(predictions.id, part))
  if (unexplained.length > 0)
    console.warn('[kalshi] fills don’t account for', unexplained.length)
}

/** Accounts due a sync (not synced in `everyMs`), oldest first. */
export async function accountsDue(
  env: Pick<CloudflareEnv, 'DB'>,
  everyMs: number,
  limit: number,
): Promise<Array<string>> {
  const cutoff = new Date(Date.now() - everyMs).toISOString()
  const rows = await dbFromD1(env.DB)
    .select({ viewerId: kalshiAccounts.viewerId })
    .from(kalshiAccounts)
    .where(
      or(
        sql`${kalshiAccounts.syncedAt} is null`,
        lt(kalshiAccounts.syncedAt, cutoff),
      ),
    )
    .orderBy(kalshiAccounts.syncedAt)
    .limit(limit)
  return rows.map((r) => r.viewerId)
}
