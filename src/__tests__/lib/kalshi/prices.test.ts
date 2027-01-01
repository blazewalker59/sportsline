/**
 * Reading Kalshi's prices: a failed read is never recorded as a price.
 * Kalshi is a stand-in; rows land in the real migrations. Bun only.
 */

import { sql } from 'drizzle-orm'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { asWritten } from '../../helpers/asWritten'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv, Database } from '@/lib/db'
import type * as KalshiClient from '@/lib/kalshi/client'

const state = vi.hoisted(() => ({
  db: null as unknown,
  /** Whose read fails. */
  down: new Set<string>(),
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/kalshi/account', () => ({
  loadAccount: (_env: unknown, viewerId: string) =>
    Promise.resolve({ keyId: viewerId, signer: {} }),
}))
vi.mock('@/lib/kalshi/client', async (original) => ({
  ...(await original<typeof KalshiClient>()),
  markets: (account: { keyId: string }, tickers: Array<string>) =>
    state.down.has(account.keyId)
      ? Promise.reject(new Error('Kalshi 503'))
      : Promise.resolve(
          tickers.map((ticker) => ({
            ticker,
            event_ticker: 'E',
            yes_bid_dollars: '0.6000',
            yes_ask_dollars: '0.6200',
          })),
        ),
}))

const env = { DB: {} } as CloudflareEnv

describe.skipIf(!isBun)('refreshPrices', () => {
  let db: Database

  beforeEach(async () => {
    const fresh = await sqliteDb()
    db = fresh.db as unknown as Database
    state.db = fresh.db
    state.down = new Set()
    fresh.sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0),('u2','W','w@example.com',1,0,0)",
    )
    for (const [viewer, ticker] of [
      ['u1', 'A'],
      ['u2', 'B'],
    ]) {
      fresh.sqlite.run(
        `INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('${viewer}~${ticker}','${viewer}','${ticker}','single','yes','T',10,4,'open','x','x')`,
      )
      fresh.sqlite.run(
        `INSERT INTO kalshi_markets (ticker,event_ticker,title,yes_bid,yes_ask,updated_at) VALUES ('${ticker}','E','T',0.3,0.32,'2026-10-01T00:00:00.000Z')`,
      )
    }
  })

  const points = async () => {
    await asWritten(db)
    return db.all<{ ticker: string; chance: number }>(
      sql`SELECT ticker, chance FROM kalshi_prices ORDER BY ticker`,
    )
  }

  it('adds a point of history from the prices just read', async () => {
    const { refreshPrices } = await import('@/lib/kalshi/prices')
    expect(await refreshPrices(env)).toBe(2)
    expect(await points()).toEqual([
      { ticker: 'A', chance: 0.61 },
      { ticker: 'B', chance: 0.61 },
    ])
  })

  it('adds none for a Viewer whose prices couldn’t be read, and says so', async () => {
    const { refreshPrices } = await import('@/lib/kalshi/prices')
    state.down.add('u1')
    await expect(refreshPrices(env, 'u1')).rejects.toThrow('Kalshi 503')
    expect(await points()).toEqual([])
    // Another Viewer's are still read and kept.
    await expect(refreshPrices(env)).rejects.toThrow('Kalshi 503')
    expect(await points()).toEqual([{ ticker: 'B', chance: 0.61 }])
  })

  it('dates an open Prediction by when its market was last read', async () => {
    const { refreshPrices } = await import('@/lib/kalshi/prices')
    const { readPredictions } = await import('@/lib/kalshi/read')
    const viewer = { id: 'u1', name: 'V', email: 'v@example.com', image: null }
    const at = async () => (await readPredictions({ db, viewer }))[0].pricedAt
    expect(await at()).toBe('2026-10-01T00:00:00.000Z')
    await refreshPrices(env, 'u1')
    expect(Date.now() - Date.parse((await at())!)).toBeLessThan(60_000)
  })
})
