/**
 * Kalshi's Trade API: reads (docs/adr/0003), and placing an order a
 * Viewer approved (docs/adr/0008). Every request is signed
 * with a Viewer's key, market data (prices, games, players, combo legs)
 * included: Kalshi rejects unsigned requests from Cloudflare's shared
 * addresses with 429, while signed ones count against that Viewer's own
 * rate limit. Requests are paced well under Kalshi's basic tier (about 20
 * a second). Prices are dollar strings ("0.3400"), counts fixed-point
 * strings ("10.00").
 */

import { signMessage } from './keys'
import type { SigningKey } from './keys'
import { fetchWithRetry, withDeadline } from '@/lib/sources/pool'

export const KALSHI_HOST = 'https://api.elections.kalshi.com'
const PREFIX = '/trade-api/v2'

export interface KalshiAccount {
  keyId: string
  signer: SigningKey
}

export class KalshiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message)
  }
}

async function read<T>(res: Response, path: string): Promise<T> {
  if (!res.ok) {
    // Kalshi says why in its body (`permission_denied`, a missing filter).
    const detail = await res.text().catch(() => '')
    throw new KalshiError(
      res.status,
      `Kalshi ${res.status} for ${path}${detail ? `: ${detail.slice(0, 300)}` : ''}`,
    )
  }
  return (await res.json()) as T
}

/** Kalshi is given this long to answer a write. */
export const WRITE_TIMEOUT_MS = 15_000

/** At least this long between Kalshi requests from one isolate. */
const MIN_GAP_MS = 120
let nextSlot = 0

async function pace(): Promise<void> {
  const now = Date.now()
  const at = Math.max(now, nextSlot)
  nextSlot = at + MIN_GAP_MS
  if (at > now) await new Promise((r) => setTimeout(r, at - now))
}

/** A signed read, of the Viewer's account or of market data. */
export async function signedGet<T>(
  account: KalshiAccount,
  path: string,
): Promise<T> {
  await pace()
  const timestamp = String(Date.now())
  // Kalshi signs timestamp + method + path, without the query string.
  const signature = await signMessage(
    account.signer,
    `${timestamp}GET${PREFIX}${path.split('?')[0]}`,
  )
  const res = await fetchWithRetry(`${KALSHI_HOST}${PREFIX}${path}`, {
    headers: {
      accept: 'application/json',
      'KALSHI-ACCESS-KEY': account.keyId,
      'KALSHI-ACCESS-TIMESTAMP': timestamp,
      'KALSHI-ACCESS-SIGNATURE': signature,
    },
  })
  return read<T>(res, path)
}

/**
 * A signed write: placing an order (an Agent's approved one, docs/adr/0008,
 * or a Viewer's cash out, docs/adr/0012), or a cash out's quote request.
 * Never retried: a lost reply could mean it went through. Given up on after
 * WRITE_TIMEOUT_MS, which is a lost reply too, not a refusal (KalshiError).
 */
async function signedWrite<T>(
  account: KalshiAccount,
  method: 'POST' | 'PUT' | 'DELETE',
  path: string,
  body?: unknown,
): Promise<T> {
  await pace()
  const timestamp = String(Date.now())
  // Kalshi signs timestamp + method + path, without the query string.
  const signature = await signMessage(
    account.signer,
    `${timestamp}${method}${PREFIX}${path.split('?')[0]}`,
  )
  return withDeadline(WRITE_TIMEOUT_MS, async (signal) => {
    const res = await fetch(`${KALSHI_HOST}${PREFIX}${path}`, {
      method,
      headers: {
        accept: 'application/json',
        ...(body === undefined ? {} : { 'content-type': 'application/json' }),
        'KALSHI-ACCESS-KEY': account.keyId,
        'KALSHI-ACCESS-TIMESTAMP': timestamp,
        'KALSHI-ACCESS-SIGNATURE': signature,
      },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
      signal,
    })
    if (!res.ok) {
      // Kalshi explains a refusal in its body (e.g. insufficient balance).
      const detail = await res.text().catch(() => '')
      throw new KalshiError(
        res.status,
        `Kalshi ${res.status} for ${path}${detail ? `: ${detail.slice(0, 300)}` : ''}`,
      )
    }
    const text = await res.text()
    return (text ? JSON.parse(text) : {}) as T
  })
}

export function signedPost<T>(
  account: KalshiAccount,
  path: string,
  body: unknown,
): Promise<T> {
  return signedWrite<T>(account, 'POST', path, body)
}

export function signedPut<T>(
  account: KalshiAccount,
  path: string,
  body: unknown,
): Promise<T> {
  return signedWrite<T>(account, 'PUT', path, body)
}

export function signedDelete<T>(
  account: KalshiAccount,
  path: string,
): Promise<T> {
  return signedWrite<T>(account, 'DELETE', path)
}

// ─── Shapes (loose: every field may be absent) ─────────────────────────────

export interface KalshiApiKey {
  api_key_id: string
  name?: string
  scopes?: Array<string>
}

export interface KalshiMarketPosition {
  ticker: string
  /** Positive: YES contracts; negative: NO. */
  position_fp?: string
  market_exposure_dollars?: string
  total_traded_dollars?: string
  realized_pnl_dollars?: string
  fees_paid_dollars?: string
  last_updated_ts?: string
}

/** Part of an order matched. */
export interface KalshiFill {
  fill_id?: string
  /** The same id, under its older name. */
  trade_id?: string
  ticker?: string
  market_ticker?: string
  /** The side it bought: buying NO and selling YES are both `no`. */
  outcome_side?: string
  /** What `outcome_side` replaced; Kalshi may stop sending these. */
  action?: string
  side?: string
  count_fp?: string
  yes_price_dollars?: string
  no_price_dollars?: string
  fee_cost?: string
  created_time?: string
}

/**
 * How a market settled for this account. Both sides are counted in full:
 * contracts sold are there as bought of the other side (kalshi/sold.ts).
 */
export interface KalshiSettlement {
  ticker: string
  event_ticker?: string
  market_result?: string
  yes_count_fp?: string
  yes_total_cost_dollars?: string
  no_count_fp?: string
  no_total_cost_dollars?: string
  /** Integer cents, rounded down. */
  revenue?: number
  /** The same in full; Kalshi has sent it since December 2026. */
  revenue_dollars?: string
  /** Payout of one YES contract, in cents (null for most binary markets). */
  value?: number | null
  /** The same in full. */
  value_dollars?: string | null
  fee_cost?: string
  settled_time?: string
}

export interface KalshiLeg {
  event_ticker: string
  market_ticker: string
  side: 'yes' | 'no'
}

export interface KalshiMarket {
  ticker: string
  event_ticker: string
  title?: string
  yes_sub_title?: string
  no_sub_title?: string
  status?: string
  result?: string
  yes_bid_dollars?: string
  yes_ask_dollars?: string
  no_bid_dollars?: string
  no_ask_dollars?: string
  last_price_dollars?: string
  /** What one YES contract pays, once it's determined. */
  settlement_value_dollars?: string | null
  custom_strike?: Record<string, string>
  floor_strike?: number
  strike_type?: string
  mve_collection_ticker?: string
  mve_selected_legs?: Array<KalshiLeg>
  close_time?: string
}

export interface KalshiMilestone {
  id: string
  type?: string
  title?: string
  start_date?: string
  details?: {
    league?: string
    home_team_id?: string
    away_team_id?: string
    status?: string
  }
}

export interface KalshiTarget {
  id: string
  name?: string
  type?: string
  details?: {
    abbreviation?: string
    team_name?: string
    first_name?: string
    last_name?: string
    team_id?: string
    league?: string
  }
}

// ─── Reads ─────────────────────────────────────────────────────────────────

/** The account's API keys, with their scopes (to check a key is read-only). */
export async function apiKeys(
  account: KalshiAccount,
): Promise<Array<KalshiApiKey>> {
  const r = await signedGet<{ api_keys?: Array<KalshiApiKey> }>(
    account,
    '/api_keys',
  )
  return r.api_keys ?? []
}

/** Every open position, across pages. */
export async function openPositions(
  account: KalshiAccount,
): Promise<Array<KalshiMarketPosition>> {
  const out: Array<KalshiMarketPosition> = []
  let cursor = ''
  for (let page = 0; page < 20; page++) {
    const r = await signedGet<{
      market_positions?: Array<KalshiMarketPosition>
      cursor?: string
    }>(
      account,
      `/portfolio/positions?limit=1000&count_filter=position${cursor ? `&cursor=${encodeURIComponent(cursor)}` : ''}`,
    )
    out.push(...(r.market_positions ?? []))
    cursor = r.cursor ?? ''
    if (!cursor) break
  }
  return out
}

/**
 * The Viewer's fills in these markets: every buy and sale. Pages through all
 * their fills, recent then archived (Kalshi moves older ones to
 * /historical/fills).
 */
export async function fillsIn(
  account: KalshiAccount,
  tickers: ReadonlyArray<string>,
): Promise<Array<KalshiFill>> {
  const wanted = new Set(tickers)
  const out: Array<KalshiFill> = []
  for (const path of ['/portfolio/fills', '/historical/fills']) {
    let cursor = ''
    for (let page = 0; page < 20; page++) {
      const r = await signedGet<{ fills?: Array<KalshiFill>; cursor?: string }>(
        account,
        `${path}?limit=1000${cursor ? `&cursor=${encodeURIComponent(cursor)}` : ''}`,
      )
      for (const f of r.fills ?? []) {
        const t = f.ticker ?? f.market_ticker
        if (t && wanted.has(t)) out.push(f)
      }
      cursor = r.cursor ?? ''
      if (!cursor) break
    }
  }
  return out
}

/** Recent settlements (a few pages: enough for history going forward). */
export async function recentSettlements(
  account: KalshiAccount,
  pages = 3,
): Promise<Array<KalshiSettlement>> {
  const out: Array<KalshiSettlement> = []
  let cursor = ''
  for (let page = 0; page < pages; page++) {
    const r = await signedGet<{
      settlements?: Array<KalshiSettlement>
      cursor?: string
    }>(
      account,
      `/portfolio/settlements?limit=200${cursor ? `&cursor=${encodeURIComponent(cursor)}` : ''}`,
    )
    out.push(...(r.settlements ?? []))
    cursor = r.cursor ?? ''
    if (!cursor) break
  }
  return out
}

/** An event, for its series (the page it's on at Kalshi). */
export async function event(
  account: KalshiAccount,
  eventTicker: string,
): Promise<{ event_ticker: string; series_ticker?: string } | null> {
  try {
    const r = await signedGet<{
      event?: { event_ticker: string; series_ticker?: string }
    }>(account, `/events/${encodeURIComponent(eventTicker)}`)
    return r.event ?? null
  } catch (error) {
    if (error instanceof KalshiError && error.status === 404) return null
    throw error
  }
}

/**
 * The Viewer's position in one market now, in contracts: positive YES,
 * negative NO, 0 for none.
 */
export async function positionIn(
  account: KalshiAccount,
  ticker: string,
): Promise<number> {
  const r = await signedGet<{
    market_positions?: Array<KalshiMarketPosition>
  }>(account, `/portfolio/positions?ticker=${encodeURIComponent(ticker)}`)
  const p = r.market_positions?.find((m) => m.ticker === ticker)
  return Number(p?.position_fp ?? 0) || 0
}

export async function market(
  account: KalshiAccount,
  ticker: string,
): Promise<KalshiMarket | null> {
  try {
    const r = await signedGet<{ market: KalshiMarket }>(
      account,
      `/markets/${encodeURIComponent(ticker)}`,
    )
    return r.market
  } catch (error) {
    // Some combos only answer the list endpoint.
    if (error instanceof KalshiError && error.status === 404) {
      return (await markets(account, [ticker]))[0] ?? null
    }
    throw error
  }
}

/** Prices for many markets at once (Kalshi takes a comma-joined list). */
export async function markets(
  account: KalshiAccount,
  tickers: ReadonlyArray<string>,
): Promise<Array<KalshiMarket>> {
  const out: Array<KalshiMarket> = []
  for (let i = 0; i < tickers.length; i += 50) {
    const part = tickers.slice(i, i + 50)
    const r = await signedGet<{ markets?: Array<KalshiMarket> }>(
      account,
      `/markets?limit=${part.length}&tickers=${part.map(encodeURIComponent).join(',')}`,
    )
    out.push(...(r.markets ?? []))
  }
  return out
}

/** The real-world game behind an event (its milestone), if Kalshi has one. */
export async function milestoneFor(
  account: KalshiAccount,
  eventTicker: string,
): Promise<KalshiMilestone | null> {
  const r = await signedGet<{ milestones?: Array<KalshiMilestone> }>(
    account,
    `/milestones?limit=1&related_event_ticker=${encodeURIComponent(eventTicker)}`,
  )
  return r.milestones?.[0] ?? null
}

export async function target(
  account: KalshiAccount,
  id: string,
): Promise<KalshiTarget | null> {
  const r = await signedGet<{ structured_target?: KalshiTarget }>(
    account,
    `/structured_targets/${encodeURIComponent(id)}`,
  )
  return r.structured_target ?? null
}
