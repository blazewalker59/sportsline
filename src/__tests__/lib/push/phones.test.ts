/**
 * An iPhone's Alerts end to end on the real migrations: its device token
 * over `/api/v1`, everything that takes it away, and delivery beside a
 * browser. Apple and the browsers' push service are stand-ins; nothing
 * reaches the network. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { TimelineItem } from '@/lib/model/timeline'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import type { AlertSenders } from '@/lib/push/send'
import type { Delivery } from '@/lib/push/deliver'
import { apnsConfig } from '@/lib/push/apns'
import { deliverAlerts } from '@/lib/push/deliver'
import { phoneAlertsSchema } from '@/lib/api/entitySchemas'

type Sqlite = Awaited<ReturnType<typeof sqliteDb>>['sqlite']

const state = vi.hoisted(() => ({ db: null as unknown }))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/ops/errors', () => ({ reportError: () => Promise.resolve() }))
vi.mock('@/lib/auth/server', () => ({
  getAuth: () => ({ api: { getSession: () => Promise.resolve(null) } }),
}))

const TOKEN = 'ab'.repeat(32)
const OTHER = 'cd'.repeat(40)
const PRODUCTION = 'production'

const env = (key = true) =>
  ({
    DB: {},
    IOS_APP_IDS: 'V9VDN6JF7R.dev.sportsline.phone',
    ...(key && { APNS_KEY_ID: 'KEY1234567', APNS_PRIVATE_KEY: 'p8' }),
    VIEWER_SYNC: {
      idFromName: (id: string) => id,
      get: () => ({ hitRate: () => Promise.resolve(0) }),
    },
  }) as unknown as CloudflareEnv

describe.skipIf(!isBun)('Alerts on the iPhone', () => {
  let serveApiV1: typeof ServeApiV1
  let db: Database
  let sqlite: Sqlite
  let createDevice: (
    viewer: string,
    kind?: 'device' | 'agent',
  ) => Promise<{ id: string; token: string }>

  const rows = () =>
    sqlite
      .query(
        'SELECT endpoint, viewer_id AS viewer, token_id AS device FROM push_subscriptions ORDER BY endpoint',
      )
      .all() as Array<{
      endpoint: string
      viewer: string
      device: string | null
    }>
  const call = (
    token: string,
    path: string,
    body?: unknown,
    e: CloudflareEnv = env(),
  ) =>
    serveApiV1(
      new Request(`https://sportsline.dev/api/v1${path}`, {
        method: body === undefined ? 'GET' : 'POST',
        headers: {
          authorization: `Bearer ${token}`,
          'idempotency-key': crypto.randomUUID(),
        },
        body: body === undefined ? undefined : JSON.stringify(body),
      }),
      e,
    )
  const on = (token: string, device = TOKEN, e?: CloudflareEnv) =>
    call(token, '/alerts/phone', { token: device, environment: PRODUCTION }, e)
  const status = async (token: string, environment = PRODUCTION) =>
    phoneAlertsSchema.parse(
      await (
        await call(token, `/alerts/phone?environment=${environment}`)
      ).json(),
    )

  beforeEach(async () => {
    const opened = await sqliteDb()
    state.db = opened.db
    db = opened.db as unknown as Database
    sqlite = opened.sqlite
    sqlite.run('PRAGMA foreign_keys = ON')
    for (const u of ['u1', 'u2'])
      sqlite.run(
        `INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('${u}','V','${u}@example.com',1,0,0)`,
      )
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
    const { createToken } = await import('@/lib/agents/tokens')
    createDevice = (viewer, kind = 'device') =>
      createToken(db, viewer, 'Phone', ['read'], new Date(), kind)
  })
  afterEach(() => vi.unstubAllGlobals())

  describe('its device token', () => {
    it('is kept with its sign-in, once, and says so', async () => {
      const phone = await createDevice('u1')
      expect(await status(phone.token)).toEqual({ available: true, on: false })
      const res = await on(phone.token, TOKEN.toUpperCase())
      expect(res.status).toBe(200)
      expect(await res.json()).toEqual({ available: true, on: true })
      await on(phone.token)
      expect(rows()).toEqual([
        {
          endpoint: `apns:production:${TOKEN}`,
          viewer: 'u1',
          device: phone.id,
        },
      ])
      expect(await status(phone.token)).toEqual({ available: true, on: true })
      // Another of the Viewer's phones isn't on.
      const second = await createDevice('u1')
      expect((await status(second.token)).on).toBe(false)
    })

    it('replaces the phone’s last one', async () => {
      const phone = await createDevice('u1')
      await on(phone.token)
      await on(phone.token, OTHER)
      expect(rows().map((r) => r.endpoint)).toEqual([
        `apns:production:${OTHER}`,
      ])
    })

    it('moves to whoever signs in on that phone next', async () => {
      const [first, second] = [
        await createDevice('u1'),
        await createDevice('u2'),
      ]
      await on(first.token)
      // The second sign-in had one of its own already.
      await on(second.token, OTHER)
      await on(second.token)
      expect(rows()).toEqual([
        {
          endpoint: `apns:production:${TOKEN}`,
          viewer: 'u2',
          device: second.id,
        },
      ])
    })

    it('is refused when it isn’t one, or isn’t from a signed-in app', async () => {
      const phone = await createDevice('u1')
      for (const token of ['', 'zz'.repeat(32), 'ab', 'a'.repeat(65), '../x'])
        expect((await on(phone.token, token)).status).toBe(400)
      expect(
        (
          await call(phone.token, '/alerts/phone', {
            token: TOKEN,
            environment: 'development',
          })
        ).status,
      ).toBe(400)
      expect((await call(phone.token, '/alerts/phone')).status).toBe(400)
      const agent = await createDevice('u1', 'agent')
      expect((await on(agent.token)).status).toBe(403)
      expect(rows()).toEqual([])
    })

    it('isn’t kept while there’s no key for its environment', async () => {
      const phone = await createDevice('u1')
      const off = await on(phone.token, TOKEN, env(false))
      expect(off.status).toBe(200)
      expect(await off.json()).toEqual({ available: false, on: false })
      expect(await status(phone.token, 'sandbox')).toEqual({
        available: false,
        on: false,
      })
      expect(rows()).toEqual([])
    })
  })

  describe('goes', () => {
    it('when the app turns Alerts off, and again changes nothing', async () => {
      const phone = await createDevice('u1')
      await on(phone.token)
      for (let i = 0; i < 2; i++)
        expect(
          (await call(phone.token, '/alerts/phone/remove', {})).status,
        ).toBe(204)
      expect(rows()).toEqual([])
    })

    it('when that phone signs out, and no other', async () => {
      const [a, b] = [await createDevice('u1'), await createDevice('u1')]
      await on(a.token)
      await on(b.token, OTHER)
      expect((await call(a.token, '/sign-out', {})).status).toBe(204)
      expect(rows().map((r) => r.device)).toEqual([b.id])
    })

    it('for good: a registration that lands after sign-out keeps nothing', async () => {
      const phone = await createDevice('u1')
      const { revokeDevice } = await import('@/lib/agents/tokens')
      await revokeDevice(db, { tokenId: phone.id, viewerId: 'u1' })
      const { savePhone } = await import('@/lib/push/phones')
      const ctx = { db, env: env(), viewer: { id: 'u1' } } as never
      expect(
        await savePhone(ctx, phone.id, {
          token: TOKEN,
          environment: PRODUCTION,
        }),
      ).toEqual({ available: true, on: false })
      expect(rows()).toEqual([])
    })

    it('with the account', async () => {
      await on((await createDevice('u1')).token)
      sqlite.run(`DELETE FROM user WHERE id = 'u1'`)
      expect(rows()).toEqual([])
    })
  })

  describe('delivery', () => {
    const touchdown = (id: string): TimelineItem => ({
      id,
      gameId: 'g1',
      league: 'nfl',
      sportsDay: '2026-10-01',
      kind: 'play',
      side: 'away',
      sequence: 1,
      occurredAt: new Date().toISOString(),
      segmentLabel: 'Q4 1:42',
      score: { away: 24, home: 24 },
      awayTeam: { id: 'a', abbreviation: 'PIT', logoUrl: null },
      homeTeam: { id: 'h', abbreviation: 'CLE', logoUrl: null },
      description: 'A.Rodgers pass short right to P.Freiermuth, TOUCHDOWN.',
      playType: 'Passing Touchdown',
      significance: 'scoring',
      milestone: null,
      status: 'active',
      revisedAt: null,
      overturnOf: null,
      headline: null,
      summary: null,
      players: [],
      detail: null,
    })
    const senders = (): AlertSenders => ({
      web: null,
      phone: {
        config: apnsConfig(env())!,
        token: () => Promise.resolve('jwt'),
      },
    })
    const apple = (answer: () => Promise<Response>) => {
      const asked: Array<string> = []
      vi.stubGlobal('fetch', (url: string) => {
        asked.push(url.split('/').at(-1)!)
        return answer()
      })
      return asked
    }
    const sent = () => Promise.resolve(new Response(null, { status: 200 }))

    beforeEach(async () => {
      sqlite.run(
        `INSERT INTO follows (viewer_id, kind, target, created_at) VALUES ('u1','team','a','')`,
      )
      await on((await createDevice('u1')).token)
      await on((await createDevice('u1')).token, OTHER)
    })

    it('reaches each phone, and counts once against the Viewer’s limit', async () => {
      const asked = apple(sent)
      const allow = vi.fn(() => Promise.resolve(true))
      expect(
        await deliverAlerts(db, senders(), [touchdown('p1')], allow),
      ).toEqual({ sent: 2, pruned: 0 })
      expect(asked.sort()).toEqual([TOKEN, OTHER])
      expect(allow).toHaveBeenCalledTimes(1)
    })

    it('says nothing at the level the Viewer turned off', async () => {
      const asked = apple(sent)
      sqlite.run(
        `INSERT INTO alert_settings (viewer_id, following, predictions, fantasy) VALUES ('u1','off','off','off')`,
      )
      await deliverAlerts(db, senders(), [touchdown('p1')], () =>
        Promise.resolve(true),
      )
      expect(asked).toEqual([])
    })

    it('forgets the ones Apple says are gone', async () => {
      apple(() =>
        Promise.resolve(
          new Response('{"reason":"Unregistered"}', { status: 410 }),
        ),
      )
      expect(
        await deliverAlerts(db, senders(), [touchdown('p1')], () =>
          Promise.resolve(true),
        ),
      ).toEqual({ sent: 0, pruned: 2 })
      expect(rows()).toEqual([])
    })

    it('doesn’t make the caller wait on Apple', async () => {
      let answer = () => {}
      const slow = new Promise<void>((resolve) => (answer = resolve))
      const asked = apple(() => slow.then(sent))
      let later: Promise<Delivery> | undefined
      expect(
        await deliverAlerts(
          db,
          senders(),
          [touchdown('p1'), touchdown('p2')],
          () => Promise.resolve(true),
          undefined,
          (work) => (later = work),
        ),
      ).toEqual({ sent: 0, pruned: 0 })
      answer()
      expect(await later).toEqual({ sent: 4, pruned: 0 })
      expect(asked).toHaveLength(4)
    })

    it('stops, keeping the phones, while the key is taken away', async () => {
      const asked = apple(sent)
      expect(
        await deliverAlerts(
          db,
          { web: null, phone: null },
          [touchdown('p1')],
          () => Promise.resolve(true),
        ),
      ).toEqual({ sent: 0, pruned: 0 })
      expect(asked).toEqual([])
      expect(rows()).toHaveLength(2)
    })
  })
})
