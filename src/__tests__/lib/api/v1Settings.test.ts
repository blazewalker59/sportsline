/**
 * The Viewer's settings over `/api/v1`, in process on the real migrations:
 * profit and loss in dollars or percent, and their Fantasy leagues' order,
 * on or off, and Who Has?. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { asWritten } from '../../helpers/asWritten'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import { fantasySchema, predictionsSchema } from '@/lib/api/schemas'
import {
  changeDisplaySchema,
  fantasyLeagueSettingsSchema,
} from '@/lib/api/schemasExtras'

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

const env = {
  DB: {},
  VIEWER_SYNC: {
    idFromName: (id: string) => id,
    get: () => ({ hitRate: () => Promise.resolve(0) }),
  },
} as unknown as CloudflareEnv

describe.skipIf(!isBun)('settings over /api/v1', () => {
  let serveApiV1: typeof ServeApiV1
  let sqlite: Sqlite
  let device = ''
  let agent = ''

  const post = (path: string, body: unknown, token = device) =>
    serveApiV1(
      new Request(`https://sportsline.dev/api/v1${path}`, {
        method: 'POST',
        headers: {
          authorization: `Bearer ${token}`,
          'idempotency-key': crypto.randomUUID(),
        },
        body: JSON.stringify(body),
      }),
      env,
    )
  const get = async (path: string) =>
    (
      await serveApiV1(
        new Request(`https://sportsline.dev/api/v1${path}`, {
          headers: { authorization: `Bearer ${device}` },
        }),
        env,
      )
    ).json()

  beforeEach(async () => {
    const opened = await sqliteDb()
    state.db = opened.db
    sqlite = opened.sqlite
    for (const u of ['u1', 'u2'])
      sqlite.run(
        `INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('${u}','V','${u}@example.com',1,0,0)`,
      )
    for (const [id, viewer, name] of [
      ['u1~a', 'u1', 'A'],
      ['u1~b', 'u1', 'B'],
      ['u1~c', 'u1', 'C'],
      ['u2~theirs', 'u2', 'T'],
    ])
      sqlite.run(
        `INSERT INTO fantasy_leagues (id, viewer_id, sport, league_id, season, name, updated_at) VALUES ('${id}','${viewer}','football','${id}',2026,'${name}','')`,
      )
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
    const { createToken } = await import('@/lib/agents/tokens')
    const db = opened.db as never
    device = (await createToken(db, 'u1', 'Phone', [], new Date(), 'device'))
      .token
    agent = (await createToken(db, 'u1', 'Agent')).token
  })

  describe('POST /predictions/change-display', () => {
    const PATH = '/predictions/change-display'
    const link = (viewer: string) =>
      sqlite.run(
        `INSERT INTO kalshi_accounts (viewer_id, key_id, key_type, key_ciphertext, key_iv, scopes, status, connected_at) VALUES ('${viewer}','k','rsa','x','x','[]','ok','')`,
      )

    it('saves it for this Viewer, as /predictions then says', async () => {
      link('u1')
      link('u2')
      const res = await post(PATH, { changeDisplay: 'percent' })
      expect(res.status).toBe(200)
      expect(changeDisplaySchema.parse(await res.json())).toEqual({
        changeDisplay: 'percent',
      })
      const seen = predictionsSchema.parse(await get('/predictions'))
      expect(seen.connection?.changeDisplay).toBe('percent')
      expect(
        sqlite
          .query(
            "SELECT change_display FROM kalshi_accounts WHERE viewer_id='u2'",
          )
          .get(),
      ).toEqual({ change_display: 'dollars' })
    })

    it('needs Kalshi linked, one of the two, and a device', async () => {
      const unlinked = await post(PATH, { changeDisplay: 'percent' })
      expect(unlinked.status).toBe(400)
      expect(await unlinked.text()).toContain('Link Kalshi')
      link('u1')
      expect((await post(PATH, { changeDisplay: 'euros' })).status).toBe(400)
      expect((await post(PATH, {})).status).toBe(400)
      expect(
        (await post(PATH, { changeDisplay: 'percent' }, agent)).status,
      ).toBe(403)
    })
  })

  describe('POST /fantasy/leagues', () => {
    const save = async (body: unknown) => {
      const res = await post('/fantasy/leagues', body)
      expect(res.status).toBe(200)
      return fantasyLeagueSettingsSchema.parse(await res.json())
    }
    const ids = (l: Array<{ id: string }>) =>
      l.map((x) => x.id.split('~')[1]).join('')

    it('orders them, those left out after, as /fantasy then has them', async () => {
      expect(ids(await save({ order: ['u1~c', 'u1~a', 'u1~b'] }))).toBe('cab')
      expect(ids(await save({ order: ['u1~b'] }))).toBe('bca')
      expect(ids(fantasySchema.parse(await get('/fantasy')).leagues)).toBe(
        'bca',
      )
    })

    it('changes only what’s sent', async () => {
      await save({ leagues: [{ id: 'u1~a', whoHasEnabled: true }] })
      const after = await save({
        leagues: [{ id: 'u1~a', enabled: false }, { id: 'u1~b' }],
        order: ['u1~b', 'u1~a', 'u1~c'],
      })
      expect(after).toEqual([
        { id: 'u1~b', enabled: true, whoHasEnabled: false },
        { id: 'u1~a', enabled: false, whoHasEnabled: true },
        { id: 'u1~c', enabled: true, whoHasEnabled: false },
      ])
    })

    it('saves nothing when any league isn’t theirs', async () => {
      const before = await save({ order: ['u1~a', 'u1~b', 'u1~c'] })
      for (const body of [
        {
          leagues: [
            { id: 'u1~a', enabled: false },
            { id: 'u2~theirs', enabled: false },
          ],
        },
        {
          leagues: [{ id: 'u1~a', enabled: false }],
          order: ['u2~theirs', 'u1~a'],
        },
      ])
        expect((await post('/fantasy/leagues', body)).status).toBe(404)
      expect(await save({ leagues: [] })).toEqual(before)
      await asWritten(state.db)
      expect(
        sqlite
          .query(
            "SELECT enabled, position FROM fantasy_leagues WHERE id='u2~theirs'",
          )
          .get(),
      ).toEqual({ enabled: 1, position: null })
    })

    it('refuses an empty body, a league twice, and an Agent', async () => {
      for (const body of [
        {},
        { order: ['u1~a', 'u1~a'] },
        { leagues: [{ id: 'u1~a' }, { id: 'u1~a', enabled: false }] },
        { leagues: [{ id: 'u1~a', enabled: 'no' }] },
      ])
        expect((await post('/fantasy/leagues', body)).status).toBe(400)
      expect(
        (await post('/fantasy/leagues', { order: ['u1~a'] }, agent)).status,
      ).toBe(403)
    })
  })
})
