/**
 * /api/v1 and /live's sign-in end to end, in process: the real migrations
 * on Bun's in-memory SQLite, a real API token, and Requests. The session
 * cookie is a stand-in (`cookie: session=good`). Checks every answer
 * against the published schema, and that the web app's server function
 * and its /api/v1 route answer the same. Bun only.
 */

import { beforeAll, describe, expect, it, vi } from 'vitest'
import { runWithStartContext } from '@tanstack/start-storage-context'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { CloudflareEnv } from '@/lib/db'
import type * as Db from '@/lib/db'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import type { connectLive as ConnectLive } from '@/lib/api/live'
import type { RateWindow } from '@/lib/agents/rateLimit'
import { hit } from '@/lib/agents/rateLimit'
import {
  apiErrorSchema,
  gameDetailSchema,
  gamesSchema,
  meSchema,
  timelinePageSchema,
} from '@/lib/api/schemas'

type AppDb = Awaited<ReturnType<typeof sqliteDb>>['db']
type ServerFn = (opts: { data?: unknown }) => Promise<{
  result?: unknown
  error?: unknown
}>

const state = vi.hoisted(() => ({
  db: null as unknown,
  env: null as unknown,
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
  getDb: () => state.db,
  getCloudflareEnv: () => state.env,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: () => Promise.resolve(),
  isAdmin: () => false,
}))
// The web app's session: only the right cookie is signed in, as u1.
vi.mock('@/lib/auth/server', () => ({
  getAuth: () => ({
    api: {
      getSession: ({ headers }: { headers: Headers }) =>
        Promise.resolve(
          headers.get('cookie') === 'session=good'
            ? { user: { id: 'u1', name: 'Viewer', email: 'v@example.com' } }
            : null,
        ),
    },
  }),
}))

const BASE = 'https://sportsline.dev'
const DAY = '2026-10-17'
const rates = new Map<string, Map<string, RateWindow>>()
const hubRequests: Array<Request> = []
const env = {
  DB: {},
  VIEWER_SYNC: {
    idFromName: (viewerId: string) => viewerId,
    get: (viewerId: string) => ({
      start: () => Promise.resolve(),
      hitRate: (tokenId: string) => {
        if (!rates.has(viewerId)) rates.set(viewerId, new Map())
        return Promise.resolve(hit(rates.get(viewerId)!, tokenId, Date.now()))
      },
    }),
  },
  LIVE_GAME: {
    idFromName: (id: string) => id,
    get: () => ({ refresh: () => Promise.resolve(false) }),
  },
  LIVE_HUB: {
    idFromName: (id: string) => id,
    get: () => ({
      fetch: (request: Request) => {
        hubRequests.push(request)
        return Promise.resolve(new Response('upgraded'))
      },
    }),
  },
} as unknown as CloudflareEnv
state.env = env

let token = ''
let otherToken = ''

function get(path: string, headers: Record<string, string> = {}) {
  return new Request(`${BASE}${path}`, { headers })
}
const bearer = (t = token) => ({ authorization: `Bearer ${t}` })
const cookie = { cookie: 'session=good' }

describe.skipIf(!isBun)('/api/v1', () => {
  let serveApiV1: typeof ServeApiV1
  let connectLive: typeof ConnectLive

  beforeAll(async () => {
    const { sqlite, db } = await sqliteDb()
    state.db = db
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','Viewer','v@example.com',1,0,0),('u2','Other','o@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO teams (id, league, name, abbreviation) VALUES ('tm_a','nfl','A','A'),('tm_b','nfl','B','B')",
    )
    sqlite.run(
      `INSERT INTO games (id, league, sports_day, starts_at, status, away_team_id, home_team_id, updated_at) VALUES ('gm_1','nfl','${DAY}','${DAY}T17:00:00Z','final','tm_a','tm_b','')`,
    )
    sqlite.run(
      `INSERT INTO timeline_items (id, game_id, item_key, league, sports_day, away_team_id, home_team_id, kind, sequence, occurred_at, segment_label, away_score, home_score, description, significance, status, players)
       VALUES ('it_1','gm_1','k1','nfl','${DAY}','tm_a','tm_b','play',1,'${DAY}T18:00:00Z','Q1',0,0,'Run for 4','routine','active','[]'),
              ('it_2','gm_1','k2','nfl','${DAY}','tm_a','tm_b','play',2,'${DAY}T18:05:00Z','Q1',7,0,'Touchdown','scoring','active','[]')`,
    )
    sqlite.run(
      "INSERT INTO follows (viewer_id, kind, target, created_at) VALUES ('u1','team','tm_b','2026-10-01T00:00:00Z')",
    )
    const { createToken } = await import('@/lib/agents/tokens')
    token = (await createToken(db as AppDb as never, 'u1', 'Mac app')).token
    otherToken = (await createToken(db as AppDb as never, 'u2', 'Other')).token
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
    ;({ connectLive } = await import('@/lib/api/live'))
  })

  describe('sign-in', () => {
    it('turns away a request with neither token nor session', async () => {
      const res = await serveApiV1(get('/api/v1/me'), env)
      expect(res.status).toBe(401)
      expect(res.headers.get('www-authenticate')).toMatch(/^Bearer/)
      expect(apiErrorSchema.parse(await res.json()).error.code).toBe(
        'unauthorized',
      )
    })

    it('turns away a bad token, even with a good cookie beside it', async () => {
      for (const authorization of [
        'Bearer sl_not-a-real-token',
        'Bearer not-ours',
        'Basic dXNlcjpwYXNz',
      ]) {
        const res = await serveApiV1(
          get('/api/v1/me', { authorization, ...cookie }),
          env,
        )
        expect(res.status, authorization).toBe(401)
      }
    })

    it('answers as the token’s Viewer', async () => {
      const res = await serveApiV1(get('/api/v1/me', bearer()), env)
      expect(res.status).toBe(200)
      expect(res.headers.get('cache-control')).toBe('no-store')
      const me = meSchema.parse(await res.json())
      expect(me.viewer).toEqual({
        id: 'u1',
        name: 'Viewer',
        email: 'v@example.com',
        image: null,
      })
      expect(me.follows.map((f) => f.follow)).toEqual([
        { kind: 'team', teamId: 'tm_b' },
      ])
      expect(me.leagues.order).toContain('nfl')

      const other = await serveApiV1(get('/api/v1/me', bearer(otherToken)), env)
      expect(meSchema.parse(await other.json()).viewer.id).toBe('u2')
    })

    it('still takes the web app’s session cookie', async () => {
      const res = await serveApiV1(get('/api/v1/me', cookie), env)
      expect(res.status).toBe(200)
      expect(meSchema.parse(await res.json()).viewer.id).toBe('u1')
    })

    it('stops a revoked token at once', async () => {
      const { createToken } = await import('@/lib/agents/tokens')
      const { apiTokens } = await import('@/lib/db/schema')
      const { eq } = await import('drizzle-orm')
      const db = state.db as AppDb
      const made = await createToken(db as never, 'u1', 'Old Mac')
      expect(
        (await serveApiV1(get('/api/v1/me', bearer(made.token)), env)).status,
      ).toBe(200)
      await db
        .update(apiTokens)
        .set({ revokedAt: new Date().toISOString() })
        .where(eq(apiTokens.id, made.id))
      expect(
        (await serveApiV1(get('/api/v1/me', bearer(made.token)), env)).status,
      ).toBe(401)
    })
  })

  describe('/live', () => {
    it('lets a token or a session through to the Hub, and no one else', async () => {
      hubRequests.length = 0
      const none = await connectLive(get('/live?follows=league:nfl'), env)
      expect(none.status).toBe(401)
      const bad = await connectLive(
        get('/live', { authorization: 'Bearer sl_nope' }),
        env,
      )
      expect(bad.status).toBe(401)
      expect(hubRequests).toHaveLength(0)

      expect(
        await (await connectLive(get('/live', bearer()), env)).text(),
      ).toBe('upgraded')
      expect(await (await connectLive(get('/live', cookie), env)).text()).toBe(
        'upgraded',
      )
      expect(hubRequests).toHaveLength(2)
    })
  })

  describe('reads', () => {
    it('pages a Timeline', async () => {
      const res = await serveApiV1(
        get(
          `/api/v1/timeline?sportsDay=${DAY}&follows=team:tm_b&includeRoutine=true`,
          bearer(),
        ),
        env,
      )
      expect(res.status).toBe(200)
      const page = timelinePageSchema.parse(await res.json())
      expect(page.items.map((i) => i.id)).toEqual(['it_2', 'it_1'])
      expect(page.nextBefore).toBeNull()

      const older = timelinePageSchema.parse(
        await (
          await serveApiV1(
            get(
              `/api/v1/timeline?sportsDay=${DAY}&follows=team:tm_b&includeRoutine=1&before=${encodeURIComponent(`${DAY}T18:05:00Z`)}`,
              bearer(),
            ),
            env,
          )
        ).json(),
      )
      expect(older.items.map((i) => i.id)).toEqual(['it_1'])

      const highlights = timelinePageSchema.parse(
        await (
          await serveApiV1(
            get(
              `/api/v1/timeline?sportsDay=${DAY}&follows=league:nfl`,
              bearer(),
            ),
            env,
          )
        ).json(),
      )
      expect(highlights.items.map((i) => i.id)).toEqual(['it_2'])
    })

    it('answers the same as the web app’s server function', async () => {
      const provider = (await import(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        '@/lib/timeline/server?tss-serverfn-split'
      )) as Record<string, ServerFn>
      const { serverRequestContext } = await import('@/lib/db')
      const web = await runWithStartContext(
        {
          getRouter: () => ({}) as never,
          request: new Request(`${BASE}/`),
          startOptions: {},
          contextAfterGlobalMiddlewares: {},
          executedRequestMiddlewares: new Set(),
          handlerType: 'serverFn',
        },
        () =>
          serverRequestContext.run({ headers: new Headers(cookie), env }, () =>
            provider.getTimeline_createServerFn_handler({
              data: {
                sportsDay: DAY,
                follows: 'team:tm_b',
                includeRoutine: true,
              },
            }),
          ),
      )
      expect(web.error).toBeUndefined()
      expect(timelinePageSchema.parse(web.result).items).toHaveLength(2)
      const native = await serveApiV1(
        get(
          `/api/v1/timeline?sportsDay=${DAY}&follows=team:tm_b&includeRoutine=true`,
          bearer(),
        ),
        env,
      )
      expect(await native.json()).toEqual(web.result)
    })

    it('lists a day’s Games and opens one', async () => {
      const games = gamesSchema.parse(
        await (
          await serveApiV1(get(`/api/v1/games?sportsDay=${DAY}`, bearer()), env)
        ).json(),
      )
      expect(games.map((g) => g.id)).toEqual(['gm_1'])

      const res = await serveApiV1(get('/api/v1/games/gm_1', bearer()), env)
      expect(res.status).toBe(200)
      const detail = gameDetailSchema.parse(await res.json())
      expect(detail.game.awayTeam.name).toBe('A')
      expect(detail.items.map((i) => i.id)).toEqual(['it_1', 'it_2'])
    })
  })

  describe('errors', () => {
    async function expectError(res: Response, status: number, code: string) {
      expect(res.status).toBe(status)
      expect(apiErrorSchema.parse(await res.json()).error.code).toBe(code)
    }

    it('says why a request is wrong', async () => {
      await expectError(
        await serveApiV1(get('/api/v1/games/gm_nope', bearer()), env),
        404,
        'not_found',
      )
      await expectError(
        await serveApiV1(get('/api/v1/nope', bearer()), env),
        404,
        'not_found',
      )
      const missing = await serveApiV1(get('/api/v1/timeline', bearer()), env)
      expect(missing.status).toBe(400)
      expect(apiErrorSchema.parse(await missing.json()).error.message).toMatch(
        /^follows: /,
      )
      await expectError(
        await serveApiV1(
          get('/api/v1/timeline?follows=&sportsDay=yesterday', bearer()),
          env,
        ),
        400,
        'bad_request',
      )
      await expectError(
        await serveApiV1(
          get('/api/v1/timeline?follows=&includeRoutine=maybe', bearer()),
          env,
        ),
        400,
        'bad_request',
      )
      await expectError(
        await serveApiV1(get('/api/v1/games/%E0%A4%A', bearer()), env),
        400,
        'bad_request',
      )
      await expectError(
        await serveApiV1(
          new Request(`${BASE}/api/v1/me`, {
            method: 'POST',
            headers: bearer(),
          }),
          env,
        ),
        405,
        'method_not_allowed',
      )
    })

    it('limits each token to 60 requests a minute, shared with /mcp', async () => {
      const { createToken } = await import('@/lib/agents/tokens')
      const busy = (await createToken(state.db as never, 'u1', 'Busy')).token
      for (let i = 0; i < 60; i++)
        expect(
          (await serveApiV1(get('/api/v1/games', bearer(busy)), env)).status,
        ).toBe(200)
      const over = await serveApiV1(get('/api/v1/games', bearer(busy)), env)
      await expectError(over, 429, 'rate_limited')
      expect(Number(over.headers.get('retry-after'))).toBeGreaterThan(0)
      // The session isn't counted.
      expect((await serveApiV1(get('/api/v1/games', cookie), env)).status).toBe(
        200,
      )
    })
  })
})

describe('api/schema', () => {
  it('is up to date with src/lib/api/schemas.ts', async () => {
    const { readFileSync, readdirSync } = await import('node:fs')
    const { join } = await import('node:path')
    const { apiJsonSchemas } = await import('@/lib/api/jsonSchema')
    const dir = join(process.cwd(), 'api', 'schema')
    const files = apiJsonSchemas()
    const committed = Object.fromEntries(
      readdirSync(dir)
        .filter((f) => f.endsWith('.json'))
        .map((f) => [f.slice(0, -5), readFileSync(join(dir, f), 'utf8')]),
    )
    // If this fails: bun scripts/export-api-schema.ts
    expect(committed).toEqual(files)
  })
})
