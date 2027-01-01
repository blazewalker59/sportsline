/**
 * Prediction Alerts for more Viewers than one statement can bind, on the
 * real migrations; Web Push a stand-in. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { asWritten } from '../../helpers/asWritten'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'

const state = vi.hoisted(() => ({
  db: null as unknown,
  sent: [] as Array<string>,
  payloads: [] as Array<string>,
  /** What every push answers. */
  result: 'gone' as 'sent' | 'gone' | 'failed',
}))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/push/webpush', () => ({
  // Unless a test says otherwise, every device has gone away since it
  // subscribed.
  sendPush: (
    device: { endpoint: string },
    payload: string,
    _keys: unknown,
    options?: { onFailed?: (f: { status: number; service: string }) => void },
  ) => {
    state.sent.push(device.endpoint)
    state.payloads.push(payload)
    if (state.result === 'failed')
      options?.onFailed?.({ status: 503, service: 'push' })
    return Promise.resolve(state.result)
  },
}))

const env = {
  DB: {},
  VAPID_PUBLIC_KEY: 'pub',
  VAPID_PRIVATE_JWK: '{}',
} as unknown as CloudflareEnv
const VIEWERS = 120

describe.skipIf(!isBun)('Prediction Alerts for many Viewers', () => {
  let sqlite: {
    run: (sql: string) => void
    query: (sql: string) => { get: () => unknown }
  }

  beforeEach(async () => {
    const fresh = await sqliteDb()
    sqlite = fresh.sqlite
    state.db = fresh.db
    state.sent = []
    state.payloads = []
    state.result = 'gone'
    const settledAt = new Date(Date.now() - 60_000).toISOString()
    for (let i = 0; i < VIEWERS; i++) {
      sqlite.run(
        `INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u${i}','V','v${i}@example.com',1,0,0)`,
      )
      sqlite.run(
        `INSERT INTO push_subscriptions (endpoint, viewer_id, p256dh, auth, created_at) VALUES ('https://push/${i}','u${i}','k','a','')`,
      )
      // Seen before (it has a baseline), and just settled as won.
      sqlite.run(`INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,alert_chance,status,result,pnl,opened_at,settled_at,updated_at)
        VALUES ('u${i}~p${i}','u${i}','T${i}','single','yes','T${i}',10,5,0.5,'settled','won',5,'2026-10-08T16:00:00Z','${settledAt}','x')`)
    }
  })

  it('tells each one their result, and forgets devices that are gone', async () => {
    const { sendPredictionAlerts } = await import('@/lib/push/predictionAlerts')
    await sendPredictionAlerts(env)
    expect(state.sent).toHaveLength(VIEWERS)
    expect(
      sqlite.query('SELECT count(*) AS n FROM push_subscriptions').get(),
    ).toEqual({ n: 0 })
  })

  const marked = () =>
    (
      sqlite
        .query(
          "SELECT count(*) AS n FROM alert_marks WHERE key LIKE 'settled:%'",
        )
        .get() as { n: number }
    ).n

  it('tells of one that settled in between, neither won nor lost', async () => {
    const { sendPredictionAlerts } = await import('@/lib/push/predictionAlerts')
    state.result = 'sent'
    sqlite.run("DELETE FROM predictions WHERE id <> 'u1~p1'")
    sqlite.run(
      "UPDATE predictions SET result = 'void', payout = 7.1, pnl = 2.1",
    )
    await sendPredictionAlerts(env)
    expect(state.payloads).toHaveLength(1)
    expect(state.payloads[0]).toContain('PREDICTION · Settled +$2.10')
    await sendPredictionAlerts(env)
    expect(state.payloads).toHaveLength(1)
  })

  it('promises no full payout once a Leg settled in between', async () => {
    const { sendPredictionAlerts } = await import('@/lib/push/predictionAlerts')
    state.result = 'sent'
    sqlite.run("DELETE FROM predictions WHERE id <> 'u1~p1'")
    sqlite.run(
      "UPDATE predictions SET kind = 'combo', status = 'open', result = NULL, settled_at = NULL",
    )
    for (const [i, result] of ['yes', 'scalar'].entries()) {
      sqlite.run(
        `INSERT INTO kalshi_markets (ticker,event_ticker,title,status,result,updated_at) VALUES ('L${i}','E','L${i}','finalized','${result}','x')`,
      )
      sqlite.run(
        `INSERT INTO prediction_legs (prediction_id,position,market_ticker,event_ticker,side,title) VALUES ('u1~p1',${i},'L${i}','E','yes','L${i}')`,
      )
    }
    await sendPredictionAlerts(env)
    expect(state.payloads).toHaveLength(1)
    expect(state.payloads[0]).toContain('Leg hit ✓ L0')
    expect(state.payloads[0]).toContain('1 of 2 legs in')
    expect(state.payloads[0]).not.toContain('pays')
  })

  describe('a Combo that has lost', () => {
    const legs = (...results: Array<string>) => {
      sqlite.run("DELETE FROM predictions WHERE id <> 'u1~p1'")
      sqlite.run(
        "UPDATE predictions SET kind = 'combo', status = 'open', result = NULL, settled_at = NULL",
      )
      for (const [i, result] of results.entries()) {
        sqlite.run(
          `INSERT INTO kalshi_markets (ticker,event_ticker,title,status,result,updated_at) VALUES ('L${i}','E','L${i}','active','${result}','x')`,
        )
        sqlite.run(
          `INSERT INTO prediction_legs (prediction_id,position,market_ticker,event_ticker,side,title) VALUES ('u1~p1',${i},'L${i}','E','yes','L${i}')`,
        )
      }
    }
    const settle = async (i: number, result: string) => {
      await asWritten(state.db)
      sqlite.run(
        `UPDATE kalshi_markets SET result = '${result}' WHERE ticker = 'L${i}'`,
      )
    }
    const passes = async (n = 3) => {
      const { sendPredictionAlerts } =
        await import('@/lib/push/predictionAlerts')
      for (let i = 0; i < n; i++) await sendPredictionAlerts(env)
      return state.payloads.map(
        (p) => /Leg (?:hit|missed) . L\d|Lost|Won|Settled/.exec(p)?.[0] ?? p,
      )
    }
    beforeEach(() => {
      state.result = 'sent'
    })

    it('tells its first miss and nothing after, its result included', async () => {
      legs('yes', '', '', '')
      expect(await passes()).toEqual(['Leg hit ✓ L0'])
      await settle(1, 'no')
      await passes()
      await settle(2, 'yes')
      await settle(3, 'no')
      await passes()
      sqlite.run(
        `UPDATE predictions SET status = 'settled', result = 'lost', payout = 0, pnl = -5, settled_at = '${new Date().toISOString()}'`,
      )
      expect(await passes()).toEqual(['Leg hit ✓ L0', 'Leg missed ✕ L1'])
    })

    it('tells only the miss when a hit comes with it', async () => {
      legs('yes', 'no', 'no')
      expect(await passes()).toEqual(['Leg missed ✕ L1'])
    })

    it('tells the miss again if no device took it', async () => {
      vi.spyOn(console, 'error').mockImplementation(() => {})
      legs('yes', 'no', 'no')
      state.result = 'failed'
      await passes(1)
      state.payloads = []
      state.result = 'sent'
      expect(await passes()).toEqual(['Leg missed ✕ L1'])
    })

    it('tells its result alone when that comes first', async () => {
      legs('', '')
      sqlite.run(
        `UPDATE predictions SET status = 'settled', result = 'lost', payout = 0, pnl = -5, settled_at = '${new Date().toISOString()}'`,
      )
      await passes()
      await settle(0, 'yes')
      await settle(1, 'no')
      expect(await passes()).toEqual(['Lost'])
    })

    it('isn’t one with a Leg settled in between: hits go on', async () => {
      legs('scalar', 'yes')
      expect(await passes()).toEqual(['Leg hit ✓ L1'])
    })
  })

  it('keeps a result no device took, and tells it again next pass', async () => {
    const { sendPredictionAlerts } = await import('@/lib/push/predictionAlerts')
    vi.spyOn(console, 'error').mockImplementation(() => {})
    state.result = 'failed'
    await sendPredictionAlerts(env)
    expect(state.sent).toHaveLength(VIEWERS)
    expect(marked()).toBe(0)
    // The push service refusing was reported, not dropped.
    expect(
      sqlite
        .query("SELECT scope, count FROM error_events WHERE scope = 'push'")
        .get(),
    ).toEqual({ scope: 'push', count: 1 })

    state.result = 'sent'
    state.sent = []
    await sendPredictionAlerts(env)
    expect(state.sent).toHaveLength(VIEWERS)
    expect(marked()).toBe(VIEWERS)

    // Taken: done, never told twice.
    state.sent = []
    await sendPredictionAlerts(env)
    expect(state.sent).toEqual([])
  })
})
