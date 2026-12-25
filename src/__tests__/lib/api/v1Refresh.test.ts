/**
 * `POST /api/v1/predictions/sync` and `/fantasy/sync` in process, on the
 * real migrations. Kalshi, ESPN and Sleeper are stand-ins: nothing leaves
 * the process. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import { apiErrorSchema } from '@/lib/api/schemas'
import { EspnError } from '@/lib/fantasy/client'
import { KalshiError } from '@/lib/kalshi/client'

const state = vi.hoisted(() => ({
  db: null as unknown,
  calls: [] as Array<string>,
  fail: {} as Record<string, Error | undefined>,
  connected: { espn: true, sleeper: true },
  wait: 0,
  asked: [] as Array<string>,
}))
const run = (name: string) => {
  state.calls.push(name)
  const error = state.fail[name]
  return error ? Promise.reject(error) : Promise.resolve(1)
}
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/ops/errors', () => ({ reportError: () => Promise.resolve() }))
vi.mock('@/lib/auth/server', () => ({
  getAuth: () => ({ api: { getSession: () => Promise.resolve(null) } }),
}))
vi.mock('@/lib/kalshi/sync', () => ({
  syncAccount: (_env: unknown, viewerId: string) => run(`kalshi ${viewerId}`),
  refreshPrices: (_env: unknown, viewerId: string) => run(`prices ${viewerId}`),
}))
vi.mock('@/lib/fantasy/sync', () => ({ syncAccount: () => run('espn') }))
vi.mock('@/lib/fantasy/sleeper/sync', () => ({
  syncAccount: () => run('sleeper'),
}))
vi.mock('@/lib/fantasy/discoverNow', () => ({
  discoverConnectedLeagues: () => Promise.resolve(state.connected),
}))

const env = {
  DB: {},
  VIEWER_SYNC: {
    idFromName: (id: string) => id,
    get: (viewerId: string) => ({
      hitRate: () => Promise.resolve(0),
      hitRefresh: (what: string) => {
        state.asked.push(`${viewerId} ${what}`)
        return state.wait < 0
          ? Promise.reject(new Error('down'))
          : Promise.resolve(state.wait)
      },
    }),
  },
} as unknown as CloudflareEnv

describe.skipIf(!isBun)('refreshing over /api/v1', () => {
  let serveApiV1: typeof ServeApiV1
  let device = ''
  let agent = ''

  const post = (path: string, key: string = crypto.randomUUID(), t = device) =>
    serveApiV1(
      new Request(`https://sportsline.dev/api/v1${path}`, {
        method: 'POST',
        headers: { authorization: `Bearer ${t}`, 'idempotency-key': key },
      }),
      env,
    )
  const refusal = async (res: Response) =>
    apiErrorSchema.parse(await res.json()).error

  beforeEach(async () => {
    const { db, sqlite } = await sqliteDb()
    state.db = db
    state.calls = []
    state.asked = []
    state.fail = {}
    state.connected = { espn: true, sleeper: true }
    state.wait = 0
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0),('u2','W','w@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO kalshi_accounts (viewer_id, key_id, key_type, key_ciphertext, key_iv, scopes, status, connected_at) VALUES ('u1','k','rsa','x','x','[]','ok','')",
    )
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
    const { createToken } = await import('@/lib/agents/tokens')
    device = (
      await createToken(db as never, 'u1', 'Phone', [], new Date(), 'device')
    ).token
    agent = (await createToken(db as never, 'u1', 'Agent')).token
  })

  it('reads this Viewer’s Kalshi account, then their prices', async () => {
    const key = crypto.randomUUID()
    expect((await post('/predictions/sync', key)).status).toBe(204)
    expect(state.calls).toEqual(['kalshi u1', 'prices u1'])
    // A retry of the same pull doesn't read it again.
    expect((await post('/predictions/sync', key)).status).toBe(204)
    expect(state.calls).toHaveLength(2)
  })

  it('reads ESPN and Sleeper, and is done if either answers', async () => {
    expect((await post('/fantasy/sync')).status).toBe(204)
    expect(state.calls).toEqual(['espn', 'sleeper'])
    state.fail.espn = new EspnError(503, 'ESPN 503')
    expect((await post('/fantasy/sync')).status).toBe(204)
    state.fail.sleeper = new Error('Sleeper timed out after 8000ms for x')
    const res = await post('/fantasy/sync')
    expect(res.status).toBe(400)
    expect((await refusal(res)).message).toMatch(/^ESPN didn’t answer/)
  })

  it.each([
    ['/predictions/sync', 'u1 predictions'],
    ['/fantasy/sync', 'u1 fantasy'],
  ])(
    '%s: past the limit, says when, and reads nothing',
    async (path, asked) => {
      state.wait = 42
      const key = crypto.randomUUID()
      const res = await post(path, key)
      expect(res.status).toBe(429)
      expect(res.headers.get('retry-after')).toBe('42')
      expect((await refusal(res)).code).toBe('rate_limited')
      expect(state.asked).toEqual([asked])
      expect(state.calls).toEqual([])
      // Not kept: the same key works once it may.
      state.wait = 0
      expect((await post(path, key)).status).toBe(204)
    },
  )

  it('still refreshes when the counter is down', async () => {
    state.wait = -1
    expect((await post('/predictions/sync')).status).toBe(204)
  })

  it('says whose trouble it is, and lets a passing one be retried', async () => {
    const key = crypto.randomUUID()
    state.fail['kalshi u1'] = new KalshiError(503, 'Kalshi 503')
    const down = await post('/predictions/sync', key)
    expect(down.status).toBe(400)
    expect((await refusal(down)).message).toMatch(/^Kalshi didn’t answer/)
    state.fail = {}
    expect((await post('/predictions/sync', key)).status).toBe(204)

    state.fail['kalshi u1'] = new KalshiError(401, 'Kalshi 401')
    expect((await refusal(await post('/predictions/sync'))).message).toMatch(
      /Connect it again/,
    )
    // ESPN's 403s pass; they don't mean the sign-in is over.
    state.connected = { espn: true, sleeper: false }
    state.fail.espn = new EspnError(403, 'ESPN 403')
    expect((await refusal(await post('/fantasy/sync'))).message).toMatch(
      /didn’t answer/,
    )
    // Our own trouble is a 500, not blamed on them.
    state.fail['kalshi u1'] = new Error('D1_ERROR: no such column')
    expect((await post('/predictions/sync')).status).toBe(500)
  })

  it('refuses what isn’t linked, and an Agent', async () => {
    state.connected = { espn: false, sleeper: false }
    expect((await refusal(await post('/fantasy/sync'))).message).toMatch(
      /Link ESPN or Sleeper/,
    )
    const { kalshiAccounts } = await import('@/lib/db/schema')
    await (state.db as Db.Database).delete(kalshiAccounts)
    expect((await refusal(await post('/predictions/sync'))).message).toMatch(
      /Link Kalshi/,
    )
    expect((await post('/predictions/sync', undefined, agent)).status).toBe(403)
    expect(state.calls).toEqual([])
  })
})
