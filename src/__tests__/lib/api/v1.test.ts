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
import type { Allowance, RateWindow } from '@/lib/agents/rateLimit'
import type { MatchupView } from '@/lib/fantasy/matchup'
import { hitAllowance } from '@/lib/agents/rateLimit'
import {
  apiErrorSchema,
  fantasyLeaguePageSchema,
  fantasySchema,
  gameDetailSchema,
  gameLinesSchema,
  gamesSchema,
  meSchema,
  predictionRecordSchema,
  predictionsSchema,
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
      hitRate: (tokenId: string, allowance: Allowance) => {
        if (!rates.has(viewerId)) rates.set(viewerId, new Map())
        return Promise.resolve(
          hitAllowance(rates.get(viewerId)!, tokenId, allowance, Date.now()),
        )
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
let deviceToken = ''

/** Run a web server function as the cookie's Viewer, as the app would. */
async function asWeb(
  fn: ServerFn,
  data?: unknown,
): Promise<{ result?: unknown; error?: unknown }> {
  const { serverRequestContext } = await import('@/lib/db')
  return runWithStartContext(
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
        fn({ data }),
      ),
  )
}

const MATCHUP: MatchupView = {
  sport: 'football',
  leagueName: 'Office League',
  scoringType: 'H2H_POINTS',
  matchupPeriod: 7,
  scoringPeriod: 7,
  mine: {
    teamId: 1,
    name: 'Mine',
    abbrev: 'MINE',
    logo: null,
    record: '4-2',
    score: 88.5,
    projected: 101.2,
    lineup: [
      {
        espnId: 3916387,
        name: 'Some Receiver',
        slot: 'WR',
        slotId: 4,
        positionId: 3,
        starter: true,
        points: 12.4,
        projected: 14,
        proTeamId: 2,
        injury: null,
        breakdown: [{ statId: 42, value: 64, points: 6.4 }],
        teamId: 'tm_b',
      },
    ],
  },
  opponent: null,
  asOf: '2026-10-17T18:00:00Z',
}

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
    token = (await createToken(db as AppDb as never, 'u1', 'Grok')).token
    otherToken = (await createToken(db as AppDb as never, 'u2', 'Other')).token
    deviceToken = (
      await createToken(
        db as AppDb as never,
        'u1',
        'Studio Mac',
        ['read', 'trade'],
        new Date(),
        'device',
      )
    ).token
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
          `/api/v1/timeline?sportsDay=${DAY}&scope=following&includeRoutine=true`,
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
              `/api/v1/timeline?sportsDay=${DAY}&scope=following&includeRoutine=1&before=${encodeURIComponent(`${DAY}T18:05:00Z`)}`,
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
            get(`/api/v1/timeline?sportsDay=${DAY}&scope=league:nfl`, bearer()),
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
      const web = await asWeb(provider.getTimeline_createServerFn_handler, {
        sportsDay: DAY,
        scope: 'following',
        includeRoutine: true,
      })
      expect(web.error).toBeUndefined()
      expect(timelinePageSchema.parse(web.result).items).toHaveLength(2)
      const native = await serveApiV1(
        get(
          `/api/v1/timeline?sportsDay=${DAY}&scope=following&includeRoutine=true`,
          bearer(),
        ),
        env,
      )
      // The same page; only /api/v1 carries each item's Reactions (the
      // web reads a Sports Day's tallies once, through getReactions).
      const page = timelinePageSchema.parse(await native.json())
      expect(page.items.every((i) => i.reactions)).toBe(true)
      expect({
        ...page,
        items: page.items.map(({ reactions: _reactions, ...item }) => item),
      }).toEqual(web.result)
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

    it('answers how Games’ scores went, not their Plays', async () => {
      const { games: gameRows, timelineItems } = await import('@/lib/db/schema')
      const day = '2026-10-21'
      const game = (id: string) => ({
        id,
        league: 'nba' as const,
        sportsDay: day,
        startsAt: `${day}T23:00:00Z`,
        status: 'live' as const,
        awayTeamId: 'tm_a',
        homeTeamId: 'tm_b',
        updatedAt: '',
      })
      let n = 0
      const item = (
        gameId: string,
        segmentLabel: string,
        awayScore: number,
        homeScore: number,
        more: Partial<typeof timelineItems.$inferInsert> = {},
      ) => ({
        id: `ln_${++n}`,
        gameId,
        itemKey: `k${n}`,
        league: 'nba' as const,
        sportsDay: day,
        awayTeamId: 'tm_a',
        homeTeamId: 'tm_b',
        kind: 'play' as const,
        sequence: n,
        occurredAt: `${day}T23:00:00Z`,
        segmentLabel,
        awayScore,
        homeScore,
        description: 'x',
        status: 'active' as const,
        players: [],
        ...more,
      })
      const mile = (milestone: 'segment_end' | 'final') => ({
        kind: 'milestone' as const,
        milestone,
      })
      const db = state.db as AppDb
      await db
        .insert(gameRows)
        .values([
          game('gm_l1'),
          game('gm_l2'),
          game('gm_l3'),
          { ...game('gm_l4'), league: 'mlb' as const },
        ])
      const rows = [
        item('gm_l1', 'Q1 12:00', 0, 0),
        item('gm_l1', 'Q1 11:30', 0, 0),
        item('gm_l1', 'Q1 11:10', 0, 0),
        item('gm_l1', 'Q1 11:00', 2, 0),
        item('gm_l1', 'Q1 10:00', 5, 0, { status: 'overturned' }),
        item('gm_l1', 'Q1 9:00', 2, 0),
        item('gm_l1', 'Q1 8:00', 2, 3),
        item('gm_l1', 'Q1 0.0', 2, 3, mile('segment_end')),
        item('gm_l1', 'Final', 2, 3, mile('final')),
        item('gm_l2', 'Q1 11:50', 0, 3),
        ...['Top 1st', 'Top 1st', 'Top 1st', 'Bot 1st'].map((half) =>
          item('gm_l4', half, 0, 0, { league: 'mlb' }),
        ),
      ]
      for (const row of rows) await db.insert(timelineItems).values(row)
      const ask = (query: string) =>
        serveApiV1(get(`/api/v1/games/lines${query}`, bearer()), env)
      const res = await ask('?games=gm_l2,gm_l1,gm_l3,gm_nope,gm_l1,gm_l4')
      expect(res.status).toBe(200)
      expect(gameLinesSchema.parse(await res.json())).toEqual({
        games: [
          { gameId: 'gm_l2', scores: [[10, 'Q1 11:50', 0, 3, 1]] },
          {
            gameId: 'gm_l1',
            scores: [
              [1, 'Q1 12:00', 0, 0, 2],
              [3, 'Q1 11:10', 0, 0, 1],
              [4, 'Q1 11:00', 2, 0, 1],
              [6, 'Q1 9:00', 2, 0, 1],
              [7, 'Q1 8:00', 2, 3, 1],
              [8, 'End of Q1', 2, 3, 1],
            ],
          },
          {
            gameId: 'gm_l4',
            scores: [
              [11, 'Top 1st', 0, 0, 2],
              [13, 'Top 1st', 0, 0, 1],
              [14, 'Bot 1st', 0, 0, 1],
            ],
          },
        ],
      })
      const many = Array.from({ length: 41 }, (_, i) => `g${i}`).join(',')
      for (const query of ['', '?games=', `?games=${many}`])
        expect((await ask(query)).status, query).toBe(400)
    })

    it('lists Games by start time, in one form, however they were stored', async () => {
      const day = '2026-10-20'
      // As text, '…18:00:15.000Z' < '…18:00:30Z' < '…18:00Z'.
      const { games: table } = await import('@/lib/db/schema')
      const row = (id: string, startsAt: string) => ({
        id,
        league: 'nfl' as const,
        sportsDay: day,
        startsAt,
        status: 'scheduled' as const,
        awayTeamId: 'tm_a',
        homeTeamId: 'tm_b',
        updatedAt: '',
      })
      await (state.db as AppDb)
        .insert(table)
        .values([
          row('gm_x', `${day}T18:00:30Z`),
          row('gm_y', `${day}T18:00Z`),
          row('gm_z', `${day}T18:00:15.000Z`),
        ])
      const games = gamesSchema.parse(
        await (
          await serveApiV1(get(`/api/v1/games?sportsDay=${day}`, bearer()), env)
        ).json(),
      )
      expect(games.map((g) => [g.id, g.startsAt])).toEqual([
        ['gm_y', `${day}T18:00:00Z`],
        ['gm_z', `${day}T18:00:15Z`],
        ['gm_x', `${day}T18:00:30Z`],
      ])
    })
  })

  describe('device tokens', () => {
    it('signs a Mac app in to /api/v1 and /live, read-only', async () => {
      const res = await serveApiV1(get('/api/v1/me', bearer(deviceToken)), env)
      expect(res.status).toBe(200)
      expect(meSchema.parse(await res.json()).viewer.id).toBe('u1')
      hubRequests.length = 0
      expect(
        await (
          await connectLive(get('/live', bearer(deviceToken)), env)
        ).text(),
      ).toBe('upgraded')

      const { apiTokens } = await import('@/lib/db/schema')
      const { eq } = await import('drizzle-orm')
      const row = await (state.db as AppDb)
        .select()
        .from(apiTokens)
        .where(eq(apiTokens.name, 'Studio Mac'))
        .get()
      // Asked for trade, but a device starts with read and account only.
      expect(row).toMatchObject({
        kind: 'device',
        scopes: ['read', 'account'],
      })
    })

    it('keeps /mcp for Agents’ tokens', async () => {
      const { serveMcp } = await import('@/lib/agents/endpoint')
      const call = (t: string) =>
        serveMcp(
          new Request(`${BASE}/mcp`, {
            method: 'POST',
            headers: { ...bearer(t), 'content-type': 'application/json' },
            body: JSON.stringify({
              jsonrpc: '2.0',
              id: 1,
              method: 'tools/list',
            }),
          }),
          env,
        )
      const agent = await call(token)
      expect(agent.status).toBe(200)
      expect(
        ((await agent.json()) as { result: { tools: Array<unknown> } }).result
          .tools.length,
      ).toBeGreaterThan(0)
      expect((await call(deviceToken)).status).toBe(401)
    })

    it('lists Mac apps beside Agents, and revokes them the same way', async () => {
      const provider = (await import(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        '@/lib/agents/server?tss-serverfn-split'
      )) as Record<string, ServerFn>
      const listed = await asWeb(provider.getApiTokens_createServerFn_handler)
      const rows = listed.result as Array<{
        name: string
        kind: string
        id: string
      }>
      expect(rows.find((r) => r.name === 'Studio Mac')?.kind).toBe('device')
      expect(rows.find((r) => r.name === 'Grok')?.kind).toBe('agent')

      const { createToken } = await import('@/lib/agents/tokens')
      const spare = await createToken(
        state.db as never,
        'u1',
        'Spare Mac',
        ['read'],
        new Date(),
        'device',
      )
      const revoked = await asWeb(
        provider.revokeApiToken_createServerFn_handler,
        {
          id: spare.id,
        },
      )
      expect(revoked.error).toBeUndefined()
      expect(
        (await serveApiV1(get('/api/v1/me', bearer(spare.token)), env)).status,
      ).toBe(401)
    })
  })

  describe('Predictions and Fantasy, read-only', () => {
    it('says when Kalshi and Fantasy aren’t linked', async () => {
      const predictions = predictionsSchema.parse(
        await (
          await serveApiV1(get('/api/v1/predictions', bearer()), env)
        ).json(),
      )
      expect(predictions).toEqual({
        linked: false,
        connection: null,
        predictions: [],
      })
      const record = predictionRecordSchema.parse(
        await (
          await serveApiV1(get('/api/v1/predictions/record', bearer()), env)
        ).json(),
      )
      expect(record).toEqual({ linked: false, record: [] })
      const fantasy = fantasySchema.parse(
        await (await serveApiV1(get('/api/v1/fantasy', bearer()), env)).json(),
      )
      expect(fantasy).toEqual({
        linked: false,
        espn: null,
        sleeper: null,
        leagues: [],
        bigNights: [],
      })
    })

    it('reads linked Predictions as the web app does', async () => {
      const db = state.db as AppDb
      const { kalshiAccounts, predictions } = await import('@/lib/db/schema')
      await db.insert(kalshiAccounts).values({
        viewerId: 'u1',
        keyId: 'key-0001',
        keyType: 'rsa',
        keyCiphertext: 'x',
        keyIv: 'x',
        scopes: ['read'],
        status: 'ok',
        lastError: null,
        connectedAt: `${DAY}T00:00:00Z`,
        syncedAt: `${DAY}T12:00:00Z`,
      } as never)
      await db.insert(predictions).values({
        id: 'u1~pr_1',
        viewerId: 'u1',
        marketTicker: 'KXNFLGAME-26OCT17AB-B',
        kind: 'single',
        side: 'yes',
        title: 'B to win',
        contracts: 10,
        cost: 4.5,
        status: 'open',
        openedAt: `${DAY}T12:00:00Z`,
        updatedAt: `${DAY}T12:00:00Z`,
      } as never)

      const res = await serveApiV1(get('/api/v1/predictions', bearer()), env)
      expect(res.status).toBe(200)
      const native = predictionsSchema.parse(await res.json())
      expect(native.linked).toBe(true)
      expect(native.connection?.keyId).toBe('key-0001')
      expect(native.predictions.map((p) => p.id)).toEqual(['u1~pr_1'])

      const views = (await import(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        '@/lib/kalshi/predictionViews?tss-serverfn-split'
      )) as Record<string, ServerFn>
      const server = (await import(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        '@/lib/kalshi/server?tss-serverfn-split'
      )) as Record<string, ServerFn>
      const webPredictions = await asWeb(
        views.getPredictions_createServerFn_handler,
      )
      const webConnection = await asWeb(
        server.getKalshiConnection_createServerFn_handler,
      )
      const webRecord = await asWeb(
        views.getPredictionRecord_createServerFn_handler,
      )
      expect(native.predictions).toEqual(webPredictions.result)
      expect(native.connection).toEqual(webConnection.result)
      const record = predictionRecordSchema.parse(
        await (
          await serveApiV1(get('/api/v1/predictions/record', bearer()), env)
        ).json(),
      )
      expect(record.record).toEqual(webRecord.result)
      expect(record.record).toHaveLength(1)
    })

    it('reads linked Fantasy leagues and one league as the web app does', async () => {
      const db = state.db as AppDb
      const { espnAccounts, fantasyLeagues } = await import('@/lib/db/schema')
      await db.insert(espnAccounts).values({
        viewerId: 'u1',
        swidCiphertext: 'x',
        swidIv: 'x',
        s2Ciphertext: 'x',
        s2Iv: 'x',
        status: 'ok',
        lastError: null,
        connectedAt: `${DAY}T00:00:00Z`,
        syncedAt: `${DAY}T12:00:00Z`,
      } as never)
      await db.insert(fantasyLeagues).values([
        {
          id: 'u1~fl_1',
          viewerId: 'u1',
          sport: 'football',
          leagueId: '123',
          season: 2026,
          teamId: 1,
          name: 'Office League',
          teamName: 'Mine',
          matchup: MATCHUP,
          standings: {
            rows: [
              {
                teamId: 1,
                name: 'Mine',
                abbrev: 'MINE',
                logo: null,
                rank: 1,
                wins: 4,
                losses: 2,
                ties: 0,
                pointsFor: 612.3,
                pointsAgainst: 580,
                streak: 'W2',
                mine: true,
              },
            ],
            playoffTeams: 4,
          },
          updatedAt: `${DAY}T12:00:00Z`,
        },
        {
          id: 'u2~fl_other',
          viewerId: 'u2',
          sport: 'football',
          leagueId: '456',
          season: 2026,
          name: 'Theirs',
          updatedAt: `${DAY}T12:00:00Z`,
        },
      ] as never)

      const fantasy = fantasySchema.parse(
        await (await serveApiV1(get('/api/v1/fantasy', bearer()), env)).json(),
      )
      expect(fantasy.linked).toBe(true)
      expect(fantasy.espn?.status).toBe('ok')
      expect(fantasy.leagues.map((l) => l.id)).toEqual(['u1~fl_1'])
      expect(fantasy.leagues[0]?.matchup?.mine.lineup[0]?.name).toBe(
        'Some Receiver',
      )

      const res = await serveApiV1(
        get('/api/v1/fantasy/u1~fl_1', bearer()),
        env,
      )
      expect(res.status).toBe(200)
      const page = fantasyLeaguePageSchema.parse(await res.json())
      expect(page.standings?.rows[0]?.streak).toBe('W2')

      const server = (await import(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        '@/lib/fantasy/server?tss-serverfn-split'
      )) as Record<string, ServerFn>
      expect(fantasy.leagues).toEqual(
        (await asWeb(server.getFantasy_createServerFn_handler)).result,
      )
      expect(fantasy.espn).toEqual(
        (await asWeb(server.getEspnConnection_createServerFn_handler)).result,
      )
      expect(page).toEqual(
        (
          await asWeb(server.getFantasyLeague_createServerFn_handler, {
            leagueId: 'u1~fl_1',
          })
        ).result,
      )

      // Another Viewer's league, or none, is not found.
      for (const id of ['u2~fl_other', 'u1~fl_nope']) {
        const missing = await serveApiV1(
          get(`/api/v1/fantasy/${id}`, bearer()),
          env,
        )
        expect(missing.status, id).toBe(404)
      }
    })

    it('serves its reads by GET only', async () => {
      for (const path of [
        '/api/v1/predictions',
        '/api/v1/predictions/record',
        '/api/v1/fantasy',
        '/api/v1/fantasy/u1~fl_1',
      ]) {
        const res = await serveApiV1(
          new Request(`${BASE}${path}`, { method: 'POST', headers: bearer() }),
          env,
        )
        expect(res.status, path).toBe(405)
        expect(res.headers.get('allow'), path).toBe('GET')
      }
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
        /^scope: /,
      )
      await expectError(
        await serveApiV1(
          get('/api/v1/timeline?scope=all&sportsDay=yesterday', bearer()),
          env,
        ),
        400,
        'bad_request',
      )
      await expectError(
        await serveApiV1(
          get('/api/v1/timeline?scope=all&includeRoutine=maybe', bearer()),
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

    it('limits an Agent’s token to 60 requests a minute, shared with /mcp', async () => {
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

    it('limits a device to 180 requests a minute, 60 of them actions', async () => {
      const { createToken } = await import('@/lib/agents/tokens')
      const device = async () =>
        (
          await createToken(
            state.db as never,
            'u1',
            'Phone',
            [],
            new Date(),
            'device',
          )
        ).token
      const read = (t: string) =>
        serveApiV1(get('/api/v1/games', bearer(t)), env)
      // Without an Idempotency-Key: counted, then refused, so nothing runs.
      const act = (t: string) =>
        serveApiV1(
          new Request(`${BASE}/api/v1/read-marker`, {
            method: 'POST',
            headers: bearer(t),
          }),
          env,
        )
      const refused = async (res: Response, message: RegExp) => {
        expect(res.status).toBe(429)
        const wait = Number(res.headers.get('retry-after'))
        expect(wait).toBeGreaterThan(0)
        expect(wait).toBeLessThanOrEqual(60)
        expect(await res.json()).toMatchObject({
          error: {
            code: 'rate_limited',
            message: expect.stringMatching(message),
          },
        })
      }

      const reader = await device()
      for (let i = 0; i < 180; i++)
        expect((await read(reader)).status).toBe(200)
      await refused(await read(reader), /at most 180 a minute per token\. Try/)

      const actor = await device()
      for (let i = 0; i < 60; i++) expect((await act(actor)).status).toBe(400)
      await refused(await act(actor), /at most 180 .*, 60 of them actions\./)
      // Out of actions, it still reads: 61 of its 180 are used.
      for (let i = 0; i < 119; i++) expect((await read(actor)).status).toBe(200)
      await refused(await read(actor), /at most 180/)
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
