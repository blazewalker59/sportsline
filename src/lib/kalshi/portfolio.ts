/**
 * Reading what a Viewer holds, whichever way they connected (docs/adr/0003,
 * 0022): with their own read-only key, or with Kalshi's sign-in.
 *
 * Two readers, kept apart on purpose. `portfolio` is the Viewer's own
 * account. `market` reads what's public (prices, games, players) and, for a
 * Viewer who signed in, is another account's key: Kalshi turns away
 * unsigned reads from Cloudflare. So only `portfolio` may ever answer what
 * someone holds. Server only.
 */

import { loadAccount } from './account'
import {
  KALSHI_HOST,
  KalshiError,
  fillsIn,
  openPositions,
  recentSettlements,
} from './client'
import { KALSHI_MCP, accessToken } from './oauth'
import type {
  KalshiAccount,
  KalshiFill,
  KalshiMarketPosition,
  KalshiSettlement,
} from './client'
import type { CloudflareEnv } from '@/lib/db'
import { dbFromD1 } from '@/lib/db'
import { serviceAccount } from '@/lib/sharp/kalshi'
import { withDeadline } from '@/lib/sources/pool'

export interface Portfolio {
  /** `complete` is false when Kalshi had more than it would send. */
  positions: () => Promise<{
    rows: Array<KalshiMarketPosition>
    complete: boolean
  }>
  settlements: () => Promise<Array<KalshiSettlement>>
  /** The fills in these markets, and which of them were asked about. */
  fills: (
    tickers: ReadonlyArray<string>,
  ) => Promise<{ fills: Array<KalshiFill>; asked: ReadonlySet<string> }>
}

export interface KalshiReader {
  portfolio: Portfolio
  market: KalshiAccount
}

/** With the Viewer's own key. */
export function keyPortfolio(account: KalshiAccount): Portfolio {
  return {
    positions: async () => ({
      rows: await openPositions(account),
      complete: true,
    }),
    settlements: () => recentSettlements(account),
    fills: async (tickers) => ({
      fills: await fillsIn(account, tickers),
      asked: new Set(tickers),
    }),
  }
}

const TIMEOUT_MS = 20_000
/** Kalshi's connector stops at three pages of anything. */
const PAGES = 3
/** Markets asked about by name each sync; the rest wait for the next. */
const FILL_MARKETS = 20

type Rows = Record<string, unknown>
const isRow = (v: unknown): v is Rows =>
  typeof v === 'object' && v !== null && !Array.isArray(v)

/** An answer we don't recognise is an error, never "you hold nothing". */
function unexpected(tool: string): KalshiError {
  return new KalshiError(502, `Kalshi’s ${tool} answered in another shape`)
}

async function callTool(
  token: string,
  name: string,
  args: Record<string, unknown>,
): Promise<Rows> {
  const text = await withDeadline(TIMEOUT_MS, async (signal) => {
    const res = await fetch(KALSHI_MCP, {
      method: 'POST',
      headers: {
        accept: 'application/json, text/event-stream',
        'content-type': 'application/json',
        'mcp-protocol-version': '2025-06-18',
        authorization: `Bearer ${token}`,
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'tools/call',
        params: { name, arguments: args },
      }),
      redirect: 'manual',
      signal,
    })
    if (!res.ok)
      throw new KalshiError(res.status, `Kalshi ${res.status}: ${name}`)
    return res.text()
  })
  // One JSON message, or the last of a stream's.
  const json = /^\s*\{/.test(text)
    ? text
    : text
        .split('\n')
        .filter((l) => l.startsWith('data:'))
        .map((l) => l.slice(5))
        .at(-1)
  let message: unknown
  try {
    message = JSON.parse(json ?? '')
  } catch {
    throw unexpected(name)
  }
  const result = isRow(message) && isRow(message.result) ? message.result : null
  if (!result) throw unexpected(name)
  const said =
    Array.isArray(result.content) && isRow(result.content[0])
      ? result.content[0].text
      : undefined
  if (result.isError) {
    // It says no more than Kalshi's status, in words.
    const status = typeof said === 'string' ? /\b([45]\d\d)\b/.exec(said) : null
    const code = status ? Number(status[1]) : 502
    throw new KalshiError(code, `Kalshi ${code}: ${name}`)
  }
  if (isRow(result.structuredContent)) return result.structuredContent
  try {
    const parsed: unknown = JSON.parse(typeof said === 'string' ? said : '')
    if (isRow(parsed)) return parsed
  } catch {
    // Below.
  }
  throw unexpected(name)
}

/** Every page of a list, each row checked. */
async function list<T>(
  token: string,
  tool: string,
  args: Record<string, unknown>,
  names: ReadonlyArray<string>,
  valid: (row: Rows) => boolean,
): Promise<{ rows: Array<T>; complete: boolean }> {
  const rows: Array<T> = []
  let cursor = ''
  for (let page = 0; page < PAGES; page++) {
    const answer = await callTool(token, tool, {
      ...args,
      ...(cursor && { cursor }),
    })
    const found = names.map((n) => answer[n]).find(Array.isArray) as
      Array<unknown> | undefined
    if (!found || !found.every((r) => isRow(r) && valid(r)))
      throw unexpected(tool)
    rows.push(...(found as Array<T>))
    const coverage = isRow(answer.coverage) ? answer.coverage : {}
    const next = [answer.cursor, answer.next_cursor, coverage.next_cursor].find(
      (c) => typeof c === 'string' && c !== '',
    ) as string | undefined
    if (!next)
      return {
        rows,
        complete: answer.truncated !== true && coverage.more_available !== true,
      }
    cursor = next
  }
  return { rows, complete: false }
}

const text = (v: unknown) => typeof v === 'string' && v !== ''

/** With Kalshi's sign-in. */
export function signedInPortfolio(token: string): Portfolio {
  return {
    positions: () =>
      list<KalshiMarketPosition>(
        token,
        'get_positions',
        { settlement_status: 'unsettled', limit: 200 },
        ['market_positions', 'positions'],
        // What a Prediction is made from: without them it would be worth $0.
        (r) =>
          text(r.ticker) &&
          text(r.position_fp) &&
          text(r.market_exposure_dollars),
      ),
    // Kalshi's API takes this sign-in for settlements directly.
    settlements: async () => {
      const out: Array<KalshiSettlement> = []
      let cursor = ''
      for (let page = 0; page < PAGES; page++) {
        const path = `/trade-api/v2/portfolio/settlements?limit=200${cursor ? `&cursor=${encodeURIComponent(cursor)}` : ''}`
        const body = await withDeadline(TIMEOUT_MS, async (signal) => {
          const res = await fetch(`${KALSHI_HOST}${path}`, {
            headers: {
              accept: 'application/json',
              authorization: `Bearer ${token}`,
            },
            redirect: 'manual',
            signal,
          })
          if (!res.ok)
            throw new KalshiError(
              res.status,
              `Kalshi ${res.status}: settlements`,
            )
          return (await res.json()) as {
            settlements?: Array<KalshiSettlement>
            cursor?: string
          }
        })
        if (!Array.isArray(body.settlements)) throw unexpected('settlements')
        out.push(...body.settlements)
        cursor = body.cursor ?? ''
        if (!cursor) break
      }
      return out
    },
    fills: async (tickers) => {
      const fills: Array<KalshiFill> = []
      const asked = new Set<string>()
      for (const ticker of new Set(tickers)) {
        if (asked.size >= FILL_MARKETS) break
        const { rows, complete } = await list<KalshiFill>(
          token,
          'get_fills',
          { market_ticker: ticker, limit: 200 },
          ['fills'],
          (r) => text(r.ticker) || text(r.market_ticker),
        )
        asked.add(ticker)
        // Part of a market's fills would add up wrong: none is better.
        if (complete)
          fills.push(
            ...rows.filter((f) => (f.ticker ?? f.market_ticker) === ticker),
          )
      }
      return { fills, asked }
    },
  }
}

type Env = Pick<
  CloudflareEnv,
  | 'DB'
  | 'KALSHI_ENCRYPTION_KEY'
  | 'CANONICAL_HOST'
  | 'OWNER_EMAILS'
  | 'ADMIN_EMAILS'
>

/** What market data is read with, for a Viewer; null if they can't. */
export async function loadMarketReader(
  env: Env,
  viewerId: string,
): Promise<KalshiAccount | null> {
  const own = await loadAccount(env, viewerId)
  if (own) return own
  // Only for someone who has connected.
  if ((await accessToken(env, viewerId)) === null) return null
  return serviceAccount(env as CloudflareEnv, dbFromD1(env.DB))
}

/** A Viewer's connection, to read with; null if not connected. */
export async function loadReader(
  env: Env,
  viewerId: string,
): Promise<KalshiReader | null> {
  const own = await loadAccount(env, viewerId)
  if (own) return { portfolio: keyPortfolio(own), market: own }
  const token = await accessToken(env, viewerId)
  if (token === null) return null
  const market = await serviceAccount(env as CloudflareEnv, dbFromD1(env.DB))
  if (!market)
    throw new KalshiError(503, 'No key to read Kalshi’s markets with')
  return { portfolio: signedInPortfolio(token), market }
}
