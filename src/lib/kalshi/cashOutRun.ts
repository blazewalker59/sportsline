/**
 * Cashing out a Prediction on Kalshi (CONTEXT.md, "Cash out";
 * docs/adr/0012), with the Viewer's trade key (docs/adr/0008), never their
 * read-only connection (docs/adr/0003). Server only.
 *
 * A single sells into its market's book: one limit order, immediate-or-
 * cancel and reduce-only, so it can never buy, open or flip a position.
 * A Combo has no book, so it sells through a quote: Sportsline asks Kalshi's
 * market makers (an RFQ), shows the best price, and accepts it when the
 * Viewer confirms; Kalshi's maker then confirms and it executes within
 * seconds. A quote has no reduce-only guard, so the Viewer's position is
 * read again just before accepting, and never more than it is sold.
 *
 * Every cash out is recorded once (its id is the order's client order id),
 * never retried, and one whose answer was lost is looked up later
 * (reconcileCashOuts, from the Viewer's ViewerSync).
 */

import { and, eq, inArray, lte } from 'drizzle-orm'
import {
  MAX_ALLOWANCE_CENTS,
  PORTFOLIO_URL,
  acceptSide,
  bestQuote,
  eventUrl,
  heldOn,
  limitFor,
  proceeds,
  sellCents,
  soldAsQuoted,
  validCount,
} from './cashOut'
import {
  KalshiError,
  event as fetchEvent,
  market as fetchMarket,
  positionIn,
  signedDelete,
  signedGet,
  signedPost,
  signedPut,
} from './client'
import { loadAccount } from './account'
import { loadMarketReader } from './portfolio'
import { placeOrder } from './orders'
import { sqlExcluded } from './markets'
import type { cashOutViewSchema } from '@/lib/api/schemas'
import type { kalshiLinksSchema } from '@/lib/api/schemasExtras'
import type { z } from 'zod'
import type { KalshiQuote } from './cashOut'
import type { KalshiAccount } from './client'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { Device } from '@/lib/agents/tokens'
import { dbFromD1 } from '@/lib/db'
import {
  cashOuts,
  kalshiEvents,
  predictionLegs,
  predictions,
} from '@/lib/db/schema'
import { fillStatus, tradeAccount, tradeKeyRow } from '@/lib/agents/trading'
import { fillsOf, findOrder } from '@/lib/agents/reconcile'
import { reportError } from '@/lib/ops/errors'
import { PriceConflict, TryAgain, UserError } from '@/lib/userError'
import { pluralize } from '@/lib/plural'
import { sealer } from '@/lib/sealed/keys'

type Env = Pick<CloudflareEnv, 'DB' | 'KALSHI_ENCRYPTION_KEY'>
type CashOutRow = typeof cashOuts.$inferSelect

export type CashOutStatus = CashOutRow['status']

/** Still in flight: the Viewer's ViewerSync looks these up. */
export const UNSETTLED_CASH_OUTS: Array<CashOutStatus> = [
  'placing',
  'accepted',
  'unknown',
  'quoting',
]

/** A quote request left open this long is dropped. */
export const QUOTE_TTL_MS = 5 * 60_000
/** After accepting: the maker confirms (3 s for a Combo) and it executes. */
const EXECUTE_WAIT_MS = 8_000
const POLL_MS = 750

/** What the Prediction sheet's Cash out shows before anything is sent. */
export interface CashOutPreview {
  kind: 'single' | 'combo'
  side: 'yes' | 'no'
  title: string
  /** Contracts held, as last synced. */
  held: number
  /** A trade key is connected: Cash out can sell. */
  trading: boolean
  /** A single's market right now (null for a Combo). */
  single: {
    open: boolean
    /** What a contract sells for now, in cents (null: no one's buying). */
    cents: number | null
    /** The order's worst price: `cents` less the allowance. */
    limitCents: number | null
  } | null
}

/** The Viewer's cash outs: the record a sheet shows, newest first. */
export type CashOutView = z.output<typeof cashOutViewSchema>

async function openPrediction(db: Database, viewerId: string, id: string) {
  const s = await sealer(db, viewerId)
  const p = s.maybe(
    predictions,
    await db
      .select()
      .from(predictions)
      .where(and(s.is(predictions.id, id), eq(predictions.viewerId, viewerId)))
      .get(),
  )
  if (!p) throw new UserError('No such Prediction.')
  if (p.status !== 'open') {
    throw new UserError(
      'This Prediction has settled: there’s nothing to cash out.',
    )
  }
  return p
}

async function trader(env: Env, db: Database, viewerId: string) {
  const key = await tradeKeyRow(db, viewerId)
  if (!key) {
    throw new UserError(
      'Cashing out sells with a Kalshi trade key. Connect one on the Agents page.',
    )
  }
  return tradeAccount(env as CloudflareEnv, key)
}

const dollars = (v: string | undefined) => {
  const n = Number(v)
  return Number.isFinite(n) ? n : null
}

/** What cashing out would do now, before anything is sent. */
export async function previewCashOut(
  env: Env,
  viewerId: string,
  predictionId: string,
): Promise<CashOutPreview> {
  const db = dbFromD1(env.DB)
  const p = await openPrediction(db, viewerId, predictionId)
  const key = await tradeKeyRow(db, viewerId)
  const base = {
    kind: p.kind,
    side: p.side,
    title: p.title,
    held: p.contracts,
    trading: Boolean(key),
  }
  if (p.kind === 'combo') return { ...base, single: null }
  const reader = key
    ? await tradeAccount(env as CloudflareEnv, key)
    : await loadMarketReader(env as CloudflareEnv, viewerId)
  if (!reader)
    return { ...base, single: { open: false, cents: null, limitCents: null } }
  const m = await fetchMarket(reader, p.marketTicker)
  const cents = m
    ? sellCents(p.side, {
        yesBid: dollars(m.yes_bid_dollars),
        noBid: dollars(m.no_bid_dollars),
      })
    : null
  return {
    ...base,
    single: {
      open: m?.status === 'active',
      cents,
      limitCents: cents === null ? null : limitFor(cents),
    },
  }
}

function view(
  row: CashOutRow,
  quote: CashOutView['quote'] = null,
): CashOutView {
  return {
    id: row.id,
    status: row.status,
    kind: row.kind,
    side: row.side,
    count: row.count,
    filledCount: row.filledCount,
    avgPriceDollars: row.avgPriceDollars,
    feesDollars: row.feesDollars,
    quote,
    error: row.error,
  }
}

async function update(
  db: Database,
  viewerId: string,
  id: string,
  set: Partial<CashOutRow>,
  now: Date,
  /** Only from these statuses (so an outcome is never overwritten). */
  from?: Array<CashOutStatus>,
): Promise<CashOutRow | undefined> {
  const s = await sealer(db, viewerId)
  const [row] = await db
    .update(cashOuts)
    .set(
      s.set(
        cashOuts,
        { id, viewerId },
        { ...set, updatedAt: now.toISOString() },
      ),
    )
    .where(
      and(
        eq(cashOuts.id, id),
        from ? inArray(cashOuts.status, from) : undefined,
      ),
    )
    .returning()
  return s.maybe(cashOuts, row as CashOutRow | undefined)
}

/** A cash out recorded under an id already used: the first one stands. */
export const ALREADY_SENT = 'This cash out was already sent.'

/**
 * Insert the record first: the same id can never be sent twice. Only the
 * id already on record is "already sent"; any other failure to write it
 * (D1 didn't answer, say) sent nothing, so it's TryAgain: the web may hold
 * again with the same id, and `/api/v1` hands the Idempotency-Key back
 * rather than replay a refusal that was never true.
 */
async function record(
  env: Env,
  db: Database,
  row: Omit<CashOutRow, 'updatedAt'>,
): Promise<void> {
  let inserted: Array<{ id: string }>
  try {
    const s = await sealer(db, row.viewerId)
    inserted = await db
      .insert(cashOuts)
      .values(s.row(cashOuts, { ...row, updatedAt: row.createdAt }))
      .onConflictDoNothing({ target: cashOuts.id })
      .returning({ id: cashOuts.id })
  } catch (error) {
    await reportError(env as CloudflareEnv, 'cash-out', error, {
      step: 'record',
      id: row.id,
    })
    throw new TryAgain(
      'Couldn’t save this cash out, so nothing was sent. Try again.',
    )
  }
  if (inserted.length === 0) throw new UserError(ALREADY_SENT)
}

/**
 * Run a cash-out step for the web or `/api/v1` alike: Kalshi's own trouble
 * (anything but a UserError) is reported and told to the Viewer in their
 * words, since nothing was sold.
 */
export async function kalshiGuarded<T>(
  env: Pick<CloudflareEnv, 'DB'>,
  step: string,
  viewerId: string,
  run: () => Promise<T>,
): Promise<T> {
  try {
    return await run()
  } catch (error) {
    if (error instanceof UserError) throw error
    await reportError(env as CloudflareEnv, 'cash-out', error, {
      step,
      viewerId,
    })
    throw new TryAgain('Kalshi didn’t answer. Nothing was sold; try again.')
  }
}

/** Kalshi refused it (4xx): nothing happened. Anything else may have. */
function refused(error: unknown): boolean {
  return (
    error instanceof KalshiError && error.status >= 400 && error.status < 500
  )
}

// ─── A single: one reduce-only order into the book ─────────────────────────

export async function sellSingle(
  env: Env,
  viewerId: string,
  input: {
    predictionId: string
    id: string
    count: number
    limitCents: number
    /**
     * Refuse, sending nothing, if a contract now sells for less than this
     * (cents): `/api/v1`'s `minProceeds`. The web leaves it to the limit.
     */
    floorCents?: number
    device?: Device | null
  },
  now = new Date(),
): Promise<CashOutView> {
  const db = dbFromD1(env.DB)
  const p = await openPrediction(db, viewerId, input.predictionId)
  if (p.kind !== 'single') throw new UserError('A Combo cashes out by quote.')
  if (!validCount(input.count, p.contracts)) {
    throw new UserError(
      `You can sell up to ${pluralize(p.contracts, 'contract')}.`,
    )
  }
  const account = await trader(env, db, viewerId)
  // The price moved more than the allowance since it was shown: show it again.
  const m = await fetchMarket(account, p.marketTicker)
  if (m?.status !== 'active') {
    throw new UserError('Kalshi isn’t trading this market right now.')
  }
  const cents = sellCents(p.side, {
    yesBid: dollars(m.yes_bid_dollars),
    noBid: dollars(m.no_bid_dollars),
  })
  if (cents === null) throw new UserError('No one’s buying this right now.')
  if (input.floorCents !== undefined && cents < input.floorCents) {
    throw new PriceConflict(
      'The price moved before it sold. Nothing was sold.',
      'price_moved',
    )
  }
  if (
    !Number.isInteger(input.limitCents) ||
    input.limitCents < 1 ||
    input.limitCents > 99 ||
    input.limitCents < cents - MAX_ALLOWANCE_CENTS
  ) {
    throw new PriceConflict(
      'The price moved before it sold. Nothing was sold.',
      'price_moved',
    )
  }

  await record(env, db, {
    id: input.id,
    viewerId,
    predictionId: p.id,
    marketTicker: p.marketTicker,
    title: p.title,
    kind: 'single',
    side: p.side,
    count: input.count,
    method: 'order',
    limitCents: input.limitCents,
    quotePrice: null,
    expectedDollars: proceeds(input.count, cents / 100).gross,
    status: 'placing',
    rfqId: null,
    quoteId: null,
    orderId: null,
    filledCount: null,
    avgPriceDollars: null,
    feesDollars: null,
    error: null,
    createdAt: now.toISOString(),
    sentAt: now.toISOString(),
    deviceTokenId: input.device?.tokenId ?? null,
    deviceName: input.device?.name ?? null,
  })
  try {
    const result = await placeOrder(
      account,
      p.marketTicker,
      {
        side: p.side,
        action: 'sell',
        count: input.count,
        limitCents: input.limitCents,
      },
      input.id,
    )
    const row = await update(
      db,
      viewerId,
      input.id,
      {
        status: fillStatus(result.filled, input.count),
        orderId: result.orderId,
        filledCount: result.filled,
        avgPriceDollars: result.avgPrice,
        feesDollars: result.fees,
      },
      now,
    )
    return view(row!)
  } catch (error) {
    await reportError(env as CloudflareEnv, 'cash-out', error, {
      step: 'order',
      id: input.id,
    })
    const row = await update(
      db,
      viewerId,
      input.id,
      {
        status: refused(error) ? 'failed' : 'unknown',
        error: error instanceof Error ? error.message : String(error),
      },
      now,
    )
    return view(row!)
  }
}

// ─── A Combo: a quote from market makers ───────────────────────────────────

interface Rfq {
  id: string
  market_ticker?: string
  status?: string
}

/** Our own open quote request on a market, to replace. */
async function ownOpenRfq(
  account: KalshiAccount,
  ticker: string,
): Promise<Rfq | null> {
  const r = await signedGet<{ rfqs?: Array<Rfq> }>(
    account,
    `/communications/rfqs?user_filter=self&status=open&market_ticker=${encodeURIComponent(ticker)}`,
  )
  return r.rfqs?.find((x) => x.market_ticker === ticker) ?? null
}

async function heldNow(
  account: KalshiAccount,
  ticker: string,
  side: 'yes' | 'no',
): Promise<number> {
  return heldOn(side, await positionIn(account, ticker))
}

/** Ask Kalshi's market makers for a price on the Combo held. */
export async function requestQuote(
  env: Env,
  viewerId: string,
  input: {
    predictionId: string
    id: string
    count: number
    device?: Device | null
  },
  now = new Date(),
): Promise<CashOutView> {
  const db = dbFromD1(env.DB)
  const p = await openPrediction(db, viewerId, input.predictionId)
  if (p.kind !== 'combo') throw new UserError('A single cashes out by order.')
  const account = await trader(env, db, viewerId)
  const held = await heldNow(account, p.marketTicker, p.side)
  if (!validCount(input.count, held)) {
    throw new UserError(
      held > 0
        ? `You can sell up to ${pluralize(held, 'contract')}.`
        : 'Kalshi shows no position here to sell.',
    )
  }
  await record(env, db, {
    id: input.id,
    viewerId,
    predictionId: p.id,
    marketTicker: p.marketTicker,
    title: p.title,
    kind: 'combo',
    side: p.side,
    count: input.count,
    method: 'quote',
    limitCents: null,
    quotePrice: null,
    expectedDollars: null,
    status: 'quoting',
    rfqId: null,
    quoteId: null,
    orderId: null,
    filledCount: null,
    avgPriceDollars: null,
    feesDollars: null,
    error: null,
    createdAt: now.toISOString(),
    sentAt: null,
    deviceTokenId: input.device?.tokenId ?? null,
    deviceName: input.device?.name ?? null,
  })
  const body = {
    market_ticker: p.marketTicker,
    contracts_fp: input.count.toFixed(2),
    rest_remainder: false,
    obscure_creator_id: true,
  }
  try {
    let rfq: { id: string }
    try {
      rfq = await signedPost<{ id: string }>(
        account,
        '/communications/rfqs',
        body,
      )
    } catch (error) {
      // One open request per market: an earlier one of ours (left open) goes.
      if (!(error instanceof KalshiError && error.status === 409)) throw error
      const old = await ownOpenRfq(account, p.marketTicker)
      if (!old) throw error
      await signedDelete(
        account,
        `/communications/rfqs/${encodeURIComponent(old.id)}`,
      )
      rfq = await signedPost<{ id: string }>(
        account,
        '/communications/rfqs',
        body,
      )
    }
    const row = await update(db, viewerId, input.id, { rfqId: rfq.id }, now)
    return view(row!)
  } catch (error) {
    await reportError(env as CloudflareEnv, 'cash-out', error, {
      step: 'rfq',
      id: input.id,
    })
    const row = await update(
      db,
      viewerId,
      input.id,
      {
        status: 'failed',
        error:
          error instanceof KalshiError && error.status === 400
            ? 'Kalshi isn’t taking quote requests on this Combo right now.'
            : error instanceof Error
              ? error.message
              : String(error),
      },
      now,
    )
    return view(row!)
  }
}

/**
 * A cash out once it has gone to Kalshi (or been decided): any single on
 * record, a Combo once past quoting. Undefined while nothing was sent: an
 * `/api/v1` retry tells the first request's outcome from it.
 */
export async function sentCashOut(
  env: Pick<Env, 'DB'>,
  viewerId: string,
  id: string,
): Promise<CashOutView | undefined> {
  const row = await cashOutRow(dbFromD1(env.DB), viewerId, id)
  return row && row.status !== 'quoting' ? view(row) : undefined
}

/**
 * A cash out as recorded, or null if nothing is under its id (so nothing
 * was sent). Reads only D1, never Kalshi: the web checks this after a sale
 * whose answer it lost, and again while it's being looked up.
 */
export async function findCashOut(
  env: Pick<Env, 'DB'>,
  viewerId: string,
  id: string,
): Promise<CashOutView | null> {
  const row = await cashOutRow(dbFromD1(env.DB), viewerId, id)
  return row ? view(row) : null
}

async function cashOutRow(db: Database, viewerId: string, id: string) {
  const s = await sealer(db, viewerId)
  return s.maybe(
    cashOuts,
    await db
      .select()
      .from(cashOuts)
      .where(and(eq(cashOuts.id, id), eq(cashOuts.viewerId, viewerId)))
      .get(),
  )
}

async function ownCashOut(db: Database, viewerId: string, id: string) {
  const row = await cashOutRow(db, viewerId, id)
  if (!row) throw new UserError('No such cash out.')
  return row
}

/**
 * The open quotes on our own request. `rfq_user_filter=self` asks as its
 * requester: without it Kalshi treats the listing as a maker's and refuses
 * a trade key (403 `permission_denied`).
 */
async function quotesFor(account: KalshiAccount, rfqId: string) {
  const r = await signedGet<{ quotes?: Array<KalshiQuote> }>(
    account,
    `/communications/quotes?rfq_id=${encodeURIComponent(rfqId)}&rfq_user_filter=self&status=open`,
  )
  return r.quotes ?? []
}

/** A cash out as it stands, with a Combo's best quote while quoting. */
export async function readCashOut(
  env: Env,
  viewerId: string,
  id: string,
  now = new Date(),
): Promise<CashOutView> {
  const db = dbFromD1(env.DB)
  const row = await ownCashOut(db, viewerId, id)
  if (row.status !== 'quoting' || !row.rfqId) return view(row)
  if (now.getTime() - Date.parse(row.createdAt) > QUOTE_TTL_MS) {
    return dropQuote(env, viewerId, id, now)
  }
  const account = await trader(env, db, viewerId)
  const best = bestQuote(row.side, await quotesFor(account, row.rfqId))
  if (!best) return view(row)
  return view(row, {
    id: best.quote.id,
    price: best.price,
    ...proceeds(row.count, best.price),
  })
}

/**
 * The Viewer takes a quote: claim the cash out (once), read the position
 * again (a quote can't be reduce-only), check the quote is still there at
 * no worse a price than they saw, and accept it. Then wait the seconds the
 * maker has to confirm and Kalshi to execute.
 */
export async function acceptQuote(
  env: Env,
  viewerId: string,
  input: { id: string; quoteId: string; price: number; device?: Device | null },
  now = new Date(),
): Promise<CashOutView> {
  const db = dbFromD1(env.DB)
  const row = await ownCashOut(db, viewerId, input.id)
  if (row.status !== 'quoting' || !row.rfqId) {
    throw new UserError('This cash out has already been decided.')
  }
  // A request is closed after QUOTE_TTL_MS in any case (docs/adr/0012).
  if (now.getTime() - Date.parse(row.createdAt) > QUOTE_TTL_MS) {
    await dropQuote(env, viewerId, row.id, now)
    throw new PriceConflict(
      'Those quotes ran out. Ask for a new price.',
      'quote_expired',
    )
  }
  const account = await trader(env, db, viewerId)
  const held = await heldNow(account, row.marketTicker, row.side)
  if (!validCount(row.count, held)) {
    await update(
      db,
      viewerId,
      row.id,
      {
        status: 'failed',
        error: 'Kalshi shows fewer contracts held than this would sell.',
      },
      now,
      ['quoting'],
    )
    throw new UserError(
      'Kalshi shows fewer contracts than this would sell, so nothing was sent.',
    )
  }
  const quotes = await quotesFor(account, row.rfqId)
  const q = quotes.find((x) => x.id === input.quoteId)
  const best = q ? bestQuote(row.side, [q]) : null
  if (!best || best.price < input.price - 1e-9) {
    throw new PriceConflict(
      'That price was withdrawn. Wait for the next one.',
      'price_moved',
    )
  }
  // One tap wins.
  const claimed = await update(
    db,
    viewerId,
    row.id,
    {
      status: 'accepted',
      quoteId: input.quoteId,
      quotePrice: best.price,
      expectedDollars: proceeds(row.count, best.price).gross,
      sentAt: now.toISOString(),
      ...(input.device
        ? { deviceTokenId: input.device.tokenId, deviceName: input.device.name }
        : {}),
    },
    now,
    ['quoting'],
  )
  if (!claimed) throw new UserError('This cash out has already been decided.')
  try {
    await signedPut(
      account,
      `/communications/rfqs/${encodeURIComponent(row.rfqId)}/quotes/${encodeURIComponent(input.quoteId)}/accept`,
      { accepted_side: acceptSide(row.side) },
    )
  } catch (error) {
    await reportError(env as CloudflareEnv, 'cash-out', error, {
      step: 'accept',
      id: row.id,
    })
    const done = await update(
      db,
      viewerId,
      row.id,
      refused(error)
        ? {
            status: 'unfilled',
            error: 'That price was gone by the time it was accepted.',
          }
        : {
            status: 'unknown',
            error: error instanceof Error ? error.message : String(error),
          },
      now,
      ['accepted'],
    )
    return view(done!)
  }
  // The maker confirms (3 s for a Combo), then it executes (1 s).
  const until = Date.now() + EXECUTE_WAIT_MS
  while (Date.now() < until) {
    await new Promise((r) => setTimeout(r, POLL_MS))
    const settled = await settleQuote(db, account, claimed, now)
    if (settled) return view(settled)
  }
  return view(await ownCashOut(db, viewerId, row.id))
}

/**
 * Settle an accepted quote from Kalshi's record; undefined if not yet.
 * Every quote on our request is read, not only the one accepted: Kalshi
 * may fill another maker's at the same price (docs: RFQ flow), and the
 * one named is then cancelled with the request though the sale went
 * through. So it's settled by whichever quote executed, and unfilled only
 * once none is accepted, confirmed or executed and the one named is gone.
 */
async function settleQuote(
  db: Database,
  account: KalshiAccount,
  row: CashOutRow,
  now: Date,
): Promise<CashOutRow | undefined> {
  if (!row.rfqId || !row.quoteId) return undefined
  let quotes: Array<KalshiQuote>
  try {
    const r = await signedGet<{ quotes?: Array<KalshiQuote> }>(
      account,
      `/communications/quotes?rfq_id=${encodeURIComponent(row.rfqId)}&rfq_user_filter=self`,
    )
    quotes = r.quotes ?? []
  } catch {
    return undefined
  }
  const executed = quotes.find(
    (q) => q.status === 'executed' || Boolean(q.executed_ts),
  )
  if (executed) {
    const orderId = executed.rfq_creator_order_id
    const fills = orderId
      ? await fillsOf(account, { side: row.side }, orderId)
      : null
    // Executed, but its fills aren't listed yet: look again.
    if (!fills || fills.filled === 0) return undefined
    const asQuoted = soldAsQuoted(row.quotePrice, fills.avgPrice)
    return update(
      db,
      row.viewerId,
      row.id,
      {
        status: asQuoted ? fillStatus(fills.filled, row.count) : 'failed',
        quoteId: executed.id,
        orderId,
        filledCount: fills.filled,
        avgPriceDollars: fills.avgPrice,
        feesDollars: fills.fees,
        error: asQuoted
          ? null
          : 'Kalshi traded this at a different price than quoted. Check your position on Kalshi.',
      },
      now,
      ['accepted', 'unknown'],
    )
  }
  const inFlight = quotes.some(
    (q) => q.status === 'accepted' || q.status === 'confirmed',
  )
  const named = quotes.find((q) => q.id === row.quoteId)
  // Not listed at all says nothing: leave it to be looked up again.
  const gone = named
    ? named.status === 'cancelled' || Boolean(named.cancelled_ts)
    : false
  if (inFlight || !gone) return undefined
  return update(
    db,
    row.viewerId,
    row.id,
    {
      status: 'unfilled',
      error: 'The market maker didn’t confirm, so nothing was sold.',
    },
    now,
    ['accepted', 'unknown'],
  )
}

/** The Viewer leaves, or no price came: close the request. */
export async function dropQuote(
  env: Env,
  viewerId: string,
  id: string,
  now = new Date(),
): Promise<CashOutView> {
  const db = dbFromD1(env.DB)
  const row = await ownCashOut(db, viewerId, id)
  if (row.status !== 'quoting') return view(row)
  const done = await update(db, viewerId, id, { status: 'expired' }, now, [
    'quoting',
  ])
  if (row.rfqId) {
    const key = await tradeKeyRow(db, viewerId)
    if (key) {
      const account = await tradeAccount(env as CloudflareEnv, key)
      await signedDelete(
        account,
        `/communications/rfqs/${encodeURIComponent(row.rfqId)}`,
      ).catch(() => undefined)
    }
  }
  return view(done ?? row)
}

// ─── Settling what's in flight (the Viewer's ViewerSync) ───────────────────

/** Left this long before it's looked up. */
export const SETTLE_AFTER_MS = 3 * 60_000

/**
 * Settle a Viewer's cash outs still in flight: an order whose answer was
 * lost (looked up by its client order id), a quote accepted but not seen
 * to execute, a quote request left open. Returns how many were settled.
 */
export async function reconcileCashOuts(
  env: Env,
  viewerId: string,
  now = new Date(),
): Promise<number> {
  const db = dbFromD1(env.DB)
  const s = await sealer(db, viewerId)
  const rows = await db
    .select()
    .from(cashOuts)
    .where(
      and(
        eq(cashOuts.viewerId, viewerId),
        inArray(cashOuts.status, UNSETTLED_CASH_OUTS),
        lte(
          cashOuts.updatedAt,
          new Date(now.getTime() - SETTLE_AFTER_MS).toISOString(),
        ),
      ),
    )
  if (rows.length === 0) return 0
  const open = s.opened(cashOuts, rows)
  const key = await tradeKeyRow(db, viewerId)
  const account = key
    ? await tradeAccount(env as CloudflareEnv, key)
    : await loadAccount(env as CloudflareEnv, viewerId)
  if (!account) return 0
  let settled = 0
  for (const row of open) {
    if (row.status === 'quoting') {
      if (key && (await dropQuote(env, viewerId, row.id, now))) settled++
      continue
    }
    if (row.method === 'quote') {
      if (await settleQuote(db, account, row, now)) settled++
      continue
    }
    const order = await findOrder(account, {
      id: row.id,
      marketTicker: row.marketTicker,
      decidedAt: row.sentAt,
      createdAt: row.createdAt,
    })
    let set: Partial<CashOutRow>
    if (!order) {
      set = {
        status: 'failed',
        error: 'Kalshi has no record of this order, so nothing was sold.',
      }
    } else {
      if (order.status === 'resting') continue
      const fills = await fillsOf(account, { side: row.side }, order.order_id)
      const reported = Number(order.fill_count_fp ?? order.fill_count ?? 0) || 0
      if (reported > fills.filled) continue
      set = {
        status: fillStatus(fills.filled, row.count),
        orderId: order.order_id,
        filledCount: fills.filled,
        avgPriceDollars: fills.avgPrice,
        feesDollars: fills.fees,
        error: null,
      }
    }
    if (await update(db, viewerId, row.id, set, now, ['placing', 'unknown']))
      settled++
  }
  return settled
}

// ─── Kalshi's pages for a Prediction ───────────────────────────────────────

export type KalshiLinks = z.output<typeof kalshiLinksSchema>

/**
 * Where a Prediction lives on Kalshi. An event's series is read from
 * Kalshi once and remembered (kalshi_events), never parsed from a ticker.
 */
export async function kalshiLinks(
  env: Env,
  viewerId: string,
  predictionId: string,
): Promise<KalshiLinks | null> {
  const db = dbFromD1(env.DB)
  const s = await sealer(db, viewerId)
  const p = s.maybe(
    predictions,
    await db
      .select()
      .from(predictions)
      .where(
        and(
          s.is(predictions.id, predictionId),
          eq(predictions.viewerId, viewerId),
        ),
      )
      .get(),
  )
  if (!p) return null
  const legs = s.opened(
    predictionLegs,
    await db
      .select()
      .from(predictionLegs)
      .where(s.is(predictionLegs.predictionId, p.id)),
  )
  const tickers = [...new Set(legs.map((l) => l.eventTicker))]
  const known = tickers.length
    ? await db
        .select({
          eventTicker: kalshiEvents.eventTicker,
          seriesTicker: kalshiEvents.seriesTicker,
        })
        .from(kalshiEvents)
        .where(s.any(kalshiEvents.eventTicker, tickers))
    : []
  const series = new Map(
    s
      .opened(kalshiEvents, known)
      .flatMap((k) =>
        k.seriesTicker ? [[k.eventTicker, k.seriesTicker]] : [],
      ),
  )
  const missing = tickers.filter((t) => !series.has(t))
  if (missing.length > 0) {
    const key = await tradeKeyRow(db, viewerId)
    const account =
      (await loadMarketReader(env as CloudflareEnv, viewerId)) ??
      (key ? await tradeAccount(env as CloudflareEnv, key) : null)
    for (const t of account ? missing : []) {
      const e = await fetchEvent(account!, t).catch(() => null)
      if (!e?.series_ticker) continue
      series.set(t, e.series_ticker)
      await db
        .insert(kalshiEvents)
        .values(
          s.row(kalshiEvents, {
            eventTicker: t,
            seriesTicker: e.series_ticker,
            checkedAt: new Date(0).toISOString(),
          }),
        )
        .onConflictDoUpdate({
          target: kalshiEvents.eventTicker,
          set: { seriesTicker: sqlExcluded('series_ticker') },
        })
    }
  }
  const legUrls: Record<string, string> = {}
  for (const t of tickers) {
    const found = series.get(t)
    if (found) legUrls[t] = eventUrl(found, t)
  }
  return {
    market:
      p.kind === 'single' && tickers[0] ? (legUrls[tickers[0]] ?? null) : null,
    portfolio: PORTFOLIO_URL,
    legs: legUrls,
  }
}
