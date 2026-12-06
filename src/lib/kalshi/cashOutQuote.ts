/**
 * Cash out as `/api/v1` offers it to a Mac app (docs/adr/0012, docs/adr/0013
 * "Actions from native"): quote, then sell at no less than the quote. A thin
 * layer over the web's own steps in ./cashOutRun.ts, with the same checks:
 *
 * - A single is quoted from previewCashOut (the market's best bid for the
 *   side held, and the order's worst price 2¢ under it), kept for
 *   SINGLE_QUOTE_TTL_MS. Selling runs sellSingle with the worst price the
 *   app's `minProceeds` sets: the same 5¢ guard, and refused before
 *   anything is sent if the market now sits under it.
 * - A Combo is quoted by requestQuote (an RFQ to Kalshi's market makers);
 *   the best maker quote arrives on readCashOut, and selling is acceptQuote
 *   at no worse a price than `minProceeds / count`.
 *
 * Server only.
 */

import { and, eq, lt } from 'drizzle-orm'
import { z } from 'zod'
import {
  QUOTE_TTL_MS,
  acceptQuote,
  previewCashOut,
  requestQuote,
  sellSingle,
} from './cashOutRun'
import { proceeds, validCount } from './cashOut'
import type { CashOutView } from './cashOutRun'
import type { CloudflareEnv } from '@/lib/db'
import type { Device } from '@/lib/agents/tokens'
import { dbFromD1 } from '@/lib/db'
import { cashOutQuotes, cashOuts } from '@/lib/db/schema'
import { PriceConflict, UserError } from '@/lib/userError'

type Env = Pick<CloudflareEnv, 'DB' | 'KALSHI_ENCRYPTION_KEY'>

/** How long a single's quoted price holds before it must be asked again. */
export const SINGLE_QUOTE_TTL_MS = 30_000

export const predictionIdInput = z.string().min(1).max(400)
export const cashOutIdInput = z.string().uuid()
export const countInput = z.number().positive().max(1_000_000)

export const cashOutQuoteInput = z
  .object({
    /** Contracts to sell; all held (as last synced) if left out. */
    count: countInput.optional(),
  })
  .meta({ id: 'CashOutQuoteInput' })

export const cashOutInput = z
  .object({
    /** From the quote. */
    cashOutId: cashOutIdInput,
    /** A single's `quote.quoteId`, or a Combo's maker quote's `id`. */
    quoteId: z.string().min(1).max(100),
    /**
     * The least, before Kalshi's fee, all `count` contracts may bring (in
     * dollars): it sets the worst price per contract.
     */
    minProceeds: z.number().positive().max(1_000_000),
  })
  .meta({ id: 'CashOutInput' })

/** What cashing out would bring now: `POST …/cash-out/quote`. */
export interface CashOutQuote {
  kind: 'single' | 'combo'
  /** The cash out's id: send it back to sell, read a Combo's by it. */
  cashOutId: string
  predictionId: string
  side: 'yes' | 'no'
  count: number
  /**
   * A single's price now. Null for a Combo until market makers answer:
   * read `GET /api/v1/cash-outs/{cashOutId}` for its best quote.
   */
  quote: {
    quoteId: string
    /** Per contract, in dollars: the best bid for the side held. */
    price: number
    /** Per contract, in dollars: the worst the order may fill at. */
    limitPrice: number
    /** All `count` contracts at `price`, Kalshi's fee and what's left. */
    gross: number
    fees: number
    net: number
    /** `count × limitPrice`: send it back as `minProceeds`. */
    minProceeds: number
  } | null
  /** Past this, selling answers 409 `quote_expired`: ask again. */
  expiresAt: string
  /** A Combo's request Kalshi refused (nothing was sent), else null. */
  error: string | null
}

const round2 = (n: number) => Math.round(n * 100) / 100

/** Quote a cash out: a single's price now, or a Combo's request for quotes. */
export async function quoteCashOut(
  env: Env,
  viewerId: string,
  predictionId: string,
  input: z.output<typeof cashOutQuoteInput>,
  device: Device | null,
  now = new Date(),
): Promise<CashOutQuote> {
  const preview = await previewCashOut(env, viewerId, predictionId)
  if (!preview.trading) {
    throw new UserError(
      'Cashing out sells with a Kalshi trade key. Connect one on the Agents page.',
    )
  }
  const count = input.count ?? preview.held
  const cashOutId = crypto.randomUUID()
  const base = {
    kind: preview.kind,
    cashOutId,
    predictionId,
    side: preview.side,
    count,
  }
  if (preview.kind === 'combo') {
    const view = await requestQuote(
      env,
      viewerId,
      { predictionId, id: cashOutId, count, device },
      now,
    )
    return {
      ...base,
      quote: null,
      expiresAt: new Date(now.getTime() + QUOTE_TTL_MS).toISOString(),
      error: view.status === 'failed' ? view.error : null,
    }
  }
  if (!validCount(count, preview.held)) {
    throw new UserError(`You can sell up to ${preview.held} contracts.`)
  }
  const single = preview.single
  if (!single?.open) {
    throw new UserError('Kalshi isn’t trading this market right now.')
  }
  if (single.cents === null || single.limitCents === null) {
    throw new UserError('No one’s buying this right now.')
  }
  const quoteId = crypto.randomUUID()
  const expiresAt = new Date(now.getTime() + SINGLE_QUOTE_TTL_MS).toISOString()
  const db = dbFromD1(env.DB)
  // The Viewer's quotes long past their time go as new ones come.
  await db
    .delete(cashOutQuotes)
    .where(
      and(
        eq(cashOutQuotes.viewerId, viewerId),
        lt(
          cashOutQuotes.expiresAt,
          new Date(now.getTime() - 24 * 60 * 60_000).toISOString(),
        ),
      ),
    )
  await db.insert(cashOutQuotes).values({
    id: quoteId,
    viewerId,
    predictionId,
    cashOutId,
    count,
    cents: single.cents,
    limitCents: single.limitCents,
    createdAt: now.toISOString(),
    expiresAt,
  })
  return {
    ...base,
    quote: {
      quoteId,
      price: single.cents / 100,
      limitPrice: single.limitCents / 100,
      ...proceeds(count, single.cents / 100),
      minProceeds: round2((count * single.limitCents) / 100),
    },
    expiresAt,
    error: null,
  }
}

/** Sell at no less than `minProceeds`: the web's sellSingle or acceptQuote. */
export async function cashOut(
  env: Env,
  viewerId: string,
  predictionId: string,
  input: z.output<typeof cashOutInput>,
  device: Device | null,
  now = new Date(),
): Promise<CashOutView> {
  const db = dbFromD1(env.DB)
  const single = await db
    .select()
    .from(cashOutQuotes)
    .where(
      and(
        eq(cashOutQuotes.id, input.quoteId),
        eq(cashOutQuotes.viewerId, viewerId),
      ),
    )
    .get()
  if (single) {
    if (
      single.predictionId !== predictionId ||
      single.cashOutId !== input.cashOutId
    )
      throw new UserError('No such quote.', 404)
    if (now.getTime() > Date.parse(single.expiresAt)) {
      throw new PriceConflict(
        'That price ran out. Ask for a new one.',
        'quote_expired',
      )
    }
    // The worst price per contract minProceeds allows, to the cent above.
    const limitCents = Math.ceil(
      (input.minProceeds * 100) / single.count - 1e-9,
    )
    if (limitCents > 99) {
      throw new UserError('minProceeds is more than this can sell for.')
    }
    return sellSingle(
      env,
      viewerId,
      {
        predictionId,
        id: input.cashOutId,
        count: single.count,
        limitCents: Math.max(1, limitCents),
        floorCents: limitCents,
        device,
      },
      now,
    )
  }
  const combo = await db
    .select({
      predictionId: cashOuts.predictionId,
      kind: cashOuts.kind,
      count: cashOuts.count,
    })
    .from(cashOuts)
    .where(
      and(eq(cashOuts.id, input.cashOutId), eq(cashOuts.viewerId, viewerId)),
    )
    .get()
  if (combo?.kind !== 'combo' || combo.predictionId !== predictionId) {
    throw new UserError('No such quote.', 404)
  }
  const price = input.minProceeds / combo.count
  if (!(price > 0 && price < 1)) {
    throw new UserError('minProceeds is more than this can sell for.')
  }
  return acceptQuote(
    env,
    viewerId,
    { id: input.cashOutId, quoteId: input.quoteId, price, device },
    now,
  )
}
