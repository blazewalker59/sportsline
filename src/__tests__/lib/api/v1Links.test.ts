/**
 * `GET /api/v1/predictions/{id}/links` in process, on the real migrations.
 * Kalshi's events are a stand-in. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'
import type * as KalshiClient from '@/lib/kalshi/client'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import { kalshiLinksSchema } from '@/lib/api/schemasExtras'

const state = vi.hoisted(() => ({
  db: null as unknown,
  /** Kalshi's events and their series; one missing can't be read. */
  events: {} as Record<string, string>,
  reads: [] as Array<string>,
}))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/ops/errors', () => ({ reportError: () => Promise.resolve() }))
vi.mock('@/lib/auth/server', () => ({
  getAuth: () => ({ api: { getSession: () => Promise.resolve(null) } }),
}))
vi.mock('@/lib/kalshi/account', () => ({
  loadAccount: () => Promise.resolve({ keyId: 'k' }),
}))
vi.mock('@/lib/kalshi/client', async (original) => ({
  ...(await original<typeof KalshiClient>()),
  event: (_account: unknown, ticker: string) => {
    state.reads.push(ticker)
    return state.events[ticker]
      ? Promise.resolve({
          event_ticker: ticker,
          series_ticker: state.events[ticker],
        })
      : Promise.reject(new Error('Kalshi 503'))
  },
}))

const env = {
  DB: {},
  VIEWER_SYNC: {
    idFromName: (id: string) => id,
    get: () => ({ hitRate: () => Promise.resolve(0) }),
  },
} as unknown as CloudflareEnv

const GAME = 'KXNFLGAME-26DEC20KCBUF'
const TOTAL = 'KXNFLTOTAL-26DEC20KCBUF'
const PORTFOLIO = 'https://kalshi.com/portfolio'

describe.skipIf(!isBun)('GET /api/v1/predictions/{id}/links', () => {
  let serveApiV1: typeof ServeApiV1
  let device = ''
  const get = (id: string) =>
    serveApiV1(
      new Request(`https://sportsline.dev/api/v1/predictions/${id}/links`, {
        headers: { authorization: `Bearer ${device}` },
      }),
      env,
    )
  const links = async (id: string) => {
    const res = await get(id)
    expect(res.status).toBe(200)
    return kalshiLinksSchema.parse(await res.json())
  }

  beforeEach(async () => {
    const { db, sqlite } = await sqliteDb()
    state.db = db
    state.events = {}
    state.reads = []
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0),('u2','W','w@example.com',1,0,0)",
    )
    for (const [id, viewer, kind, events] of [
      ['u1~one', 'u1', 'single', [GAME]],
      ['u1~combo', 'u1', 'combo', [GAME, TOTAL]],
      ['u2~theirs', 'u2', 'single', [GAME]],
    ] as const) {
      sqlite.run(
        `INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('${id}','${viewer}','${id}','${kind}','yes','T',1,0.5,'open','','')`,
      )
      events.forEach((event, i) =>
        sqlite.run(
          `INSERT INTO prediction_legs (prediction_id,position,market_ticker,event_ticker,side,title) VALUES ('${id}',${i},'${event}-X','${event}','yes','L')`,
        ),
      )
    }
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
    const { createToken } = await import('@/lib/agents/tokens')
    device = (
      await createToken(db as never, 'u1', 'Phone', [], new Date(), 'device')
    ).token
  })

  it('links a single to its event by the series Kalshi says, once', async () => {
    state.events = { [GAME]: 'KXNFLWINNER' }
    const url = 'https://kalshi.com/markets/kxnflwinner/kxnflgame-26dec20kcbuf'
    const want = { market: url, portfolio: PORTFOLIO, legs: { [GAME]: url } }
    expect(await links('u1~one')).toEqual(want)
    expect(await links('u1~one')).toEqual(want)
    expect(state.reads).toEqual([GAME])
  })

  it('sends a Combo to the portfolio, leaving out a Leg it can’t read', async () => {
    state.events = { [TOTAL]: 'KXNFLTOTAL' }
    expect(await links('u1~combo')).toEqual({
      market: null,
      portfolio: PORTFOLIO,
      legs: {
        [TOTAL]:
          'https://kalshi.com/markets/kxnfltotal/kxnfltotal-26dec20kcbuf',
      },
    })
    // Kalshi not answering is a null, never an error.
    expect((await links('u1~one')).market).toBeNull()
  })

  it('is a 404 for one that isn’t theirs, reading nothing', async () => {
    for (const id of ['u2~theirs', 'u1~nope'])
      expect((await get(id)).status).toBe(404)
    expect(state.reads).toEqual([])
  })
})
