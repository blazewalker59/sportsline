/**
 * The entity screens over /api/v1 (docs/api-v1.md, "Entity screens"), end
 * to end in process: the real migrations on Bun's in-memory SQLite, real
 * tokens, Requests. The Source is a stand-in (nothing leaves the process).
 * Checks every answer against its published schema, and that each answers
 * exactly what the web's server functions do: Play Detail, a Player's page
 * and detail, a Team's page and opening one of its Games, the Follows
 * search, Alert levels. Bun only.
 */

import { beforeAll, describe, expect, it, vi } from 'vitest'
import { runWithStartContext } from '@tanstack/start-storage-context'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { CloudflareEnv } from '@/lib/db'
import type * as Db from '@/lib/db'
import type * as Sources from '@/lib/sources'
import type * as Schedule from '@/lib/live/schedule'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import type { MatchupView } from '@/lib/fantasy/matchup'
import type { GameBox, PlayerOverview, ScheduledGame } from '@/lib/model/types'
import {
  alertLevelsSchema,
  followablesSchema,
  openedGameSchema,
  playDetailViewSchema,
  playerDetailSchema,
  playerPageSchema,
  playerScreenSchema,
  standingsSchema,
  teamScreenSchema,
} from '@/lib/api/entitySchemas'
import { apiErrorSchema } from '@/lib/api/schemas'
import { fantasyEntries, predictionsOn } from '@/lib/model/entityStakes'

type AppDb = Awaited<ReturnType<typeof sqliteDb>>['db']
type ServerFn = (opts: { data?: unknown }) => Promise<{
  result?: unknown
  error?: unknown
}>

const DAY = '2026-10-17'
const NOW = new Date(`${DAY}T18:30:00Z`)

const OVERVIEW: PlayerOverview = {
  season: {
    title: '2026 Receiving',
    stats: [{ label: 'YDS', value: '612' }],
  },
  recent: [
    {
      date: '2026-10-10',
      opponent: 'Team A Full Name',
      home: true,
      result: 'W',
      score: '24-17',
      line: '6 REC, 88 YDS',
      value: 88,
    },
  ],
  form: { label: 'Rec yds', average: 71.2, averageLabel: 'Season avg' },
  next: null,
  news: [],
  note: null,
  fantasy: 'WR12 · 98% owned',
}

const scheduled = (
  sourceGameId: string,
  sportsDay: string,
  status: ScheduledGame['status'],
  score: { away: number; home: number },
): ScheduledGame => ({
  league: 'nfl',
  sourceGameId,
  status,
  startsAt: `${sportsDay}T17:00:00Z`,
  sportsDay,
  away: {
    sourceId: '1',
    name: 'Team A Full Name',
    abbreviation: 'A',
    logoUrl: null,
  },
  home: { sourceId: '2', name: 'B', abbreviation: 'B', logoUrl: null },
  score,
})

const state = vi.hoisted(() => ({
  db: null as unknown,
  env: null as unknown,
  schedule: [] as Array<unknown>,
  scheduleFails: false,
  standingsFail: false,
  syncs: [] as Array<string>,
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
// The Source: a Team's season and a Player's overview, in process.
vi.mock('@/lib/sources', async (original) => ({
  ...(await original<typeof Sources>()),
  fetchStandings: () => {
    if (state.standingsFail) return Promise.reject(new Error('offline'))
    const team = (key: string, name: string) => ({
      key,
      name,
      shortName: name,
      abbreviation: key,
      logoUrl: null,
      record: '1–1',
      conferenceRecord: null,
      points: null,
      streak: null,
      clinched: null,
      conference: null,
      division: null,
      overallRank: 1,
      apRank: null,
    })
    return Promise.resolve({
      season: '2026',
      teams: [team('2', 'ESPN’s name'), team('99', 'Nobody')],
      views: [],
    })
  },
  sourceFor: () => ({
    source: 'espn',
    teamSchedule: () =>
      state.scheduleFails
        ? Promise.reject(new Error('offline'))
        : Promise.resolve(structuredClone(state.schedule)),
    playerOverview: () => Promise.resolve(structuredClone(OVERVIEW)),
  }),
}))
// Opening a Game syncs its League's day: here, it stores the mapping.
vi.mock('@/lib/live/schedule', async (original) => ({
  ...(await original<typeof Schedule>()),
  syncLeague: async (_env: unknown, league: string, sportsDay: string) => {
    state.syncs.push(`${league}:${sportsDay}`)
    const { sourceIds } = await import('@/lib/db/schema')
    await (state.db as AppDb).insert(sourceIds).values({
      entity: 'game',
      source: 'espn',
      sourceId: '402',
      internalId: 'gm_2',
    })
  },
}))

const BASE = 'https://sportsline.dev'
const env = {
  DB: {},
  VIEWER_SYNC: {
    idFromName: (viewerId: string) => viewerId,
    get: () => ({
      start: () => Promise.resolve(),
      hitRate: () => Promise.resolve(0),
    }),
  },
  LIVE_GAME: {
    idFromName: (id: string) => id,
    get: () => ({ refresh: () => Promise.resolve(false) }),
  },
} as unknown as CloudflareEnv
state.env = env

const BOX: GameBox = {
  linescore: {
    segments: ['1', '2', '3', '4'],
    away: [0, 0, null, null],
    home: [7, 0, null, null],
    totalColumns: ['T'],
    awayTotals: [0],
    homeTotals: [7],
  },
  tables: [
    {
      side: 'home',
      title: 'Receiving',
      columns: ['REC', 'YDS', 'TD'],
      rows: [
        {
          player: { id: 'pl_1', name: 'Some Receiver' },
          note: 'WR',
          sub: false,
          values: [3, 41, 1],
        },
      ],
    },
  ],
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
        playerId: 'pl_1',
        teamId: 'tm_b',
      },
    ],
  },
  opponent: null,
  asOf: `${DAY}T18:00:00Z`,
}

let agentToken = ''
let deviceToken = ''

const cookie = { cookie: 'session=good' }
const bearer = (t: string) => ({ authorization: `Bearer ${t}` })

function get(
  path: string,
  headers: Record<string, string> = bearer(agentToken),
) {
  return new Request(`${BASE}/api/v1${path}`, { headers })
}

function post(
  path: string,
  body: unknown,
  headers: Record<string, string> = {
    ...bearer(deviceToken),
    'idempotency-key': crypto.randomUUID(),
  },
) {
  return new Request(`${BASE}/api/v1${path}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', ...headers },
    body: JSON.stringify(body),
  })
}

/** Run a web server function as the cookie's Viewer, as the app would. */
async function asWeb(fn: ServerFn, data?: unknown) {
  const { serverRequestContext } = await import('@/lib/db')
  const out = await runWithStartContext(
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
  expect(out.error).toBeUndefined()
  // As it would cross the wire.
  return JSON.parse(JSON.stringify(out.result ?? null)) as unknown
}

/** A module's server functions, as the Start compiler splits them. */
const serverFns = (module: Promise<unknown>) =>
  module as Promise<Record<string, ServerFn>>

async function json(res: Response, status = 200): Promise<unknown> {
  expect(res.status).toBe(status)
  expect(res.headers.get('cache-control')).toBe('no-store')
  return res.json()
}

/**
 * The answer as sent, checked against its schema (whose parse would drop
 * fields the schema doesn't name, so comparisons use what was sent).
 */
function checked<T>(schema: { parse: (v: unknown) => T }, body: unknown): T {
  schema.parse(body)
  return body as T
}

async function expectError(res: Response, status: number, code: string) {
  expect(res.status).toBe(status)
  expect(apiErrorSchema.parse(await res.json()).error.code).toBe(code)
}

describe.skipIf(!isBun)('/api/v1 entity screens', () => {
  let serveApiV1: typeof ServeApiV1
  const serve = (request: Request) => serveApiV1(request, env)

  beforeAll(async () => {
    vi.useFakeTimers({ now: NOW, toFake: ['Date'] })
    const { sqlite, db } = await sqliteDb()
    state.db = db
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','Viewer','v@example.com',1,0,0),('u2','Other','o@example.com',1,0,0)",
    )
    const schema = await import('@/lib/db/schema')
    await db.insert(schema.teams).values([
      {
        id: 'tm_a',
        league: 'nfl',
        name: 'Team A Full Name',
        abbreviation: 'A',
      },
      { id: 'tm_b', league: 'nfl', name: 'B', abbreviation: 'B' },
    ] as never)
    await db.insert(schema.players).values([
      {
        id: 'pl_1',
        league: 'nfl',
        name: 'Some Receiver',
        teamId: 'tm_b',
        position: 'WR',
        headshotUrl: 'https://img/pl_1.png',
      },
      { id: 'pl_2', league: 'nfl', name: 'Free Agent Receiver', teamId: null },
    ] as never)
    await db.insert(schema.games).values({
      id: 'gm_1',
      league: 'nfl',
      sportsDay: DAY,
      startsAt: `${DAY}T17:00:00Z`,
      status: 'live',
      awayTeamId: 'tm_a',
      homeTeamId: 'tm_b',
      box: BOX,
      updatedAt: '',
    } as never)
    const play = (id: string, sequence: number, description: string) => ({
      id,
      gameId: 'gm_1',
      itemKey: id,
      league: 'nfl',
      sportsDay: DAY,
      awayTeamId: 'tm_a',
      homeTeamId: 'tm_b',
      kind: 'play',
      side: 'home',
      sequence,
      occurredAt: `${DAY}T18:0${sequence}:00Z`,
      segmentLabel: 'Q1',
      awayScore: 0,
      homeScore: sequence > 1 ? 7 : 0,
      description,
      significance: sequence > 1 ? 'scoring' : 'routine',
      status: 'active',
      players: [{ id: 'pl_1', name: 'Some Receiver', role: 'receiver' }],
    })
    await db
      .insert(schema.timelineItems)
      .values([
        play('it_1', 1, 'Pass to Some Receiver for 12'),
        play('it_2', 2, 'Some Receiver 29 yd TD reception'),
      ] as never)
    await db.insert(schema.itemPlayers).values([
      { itemId: 'it_1', playerId: 'pl_1' },
      { itemId: 'it_2', playerId: 'pl_1' },
    ])
    await db.insert(schema.sourceIds).values([
      { entity: 'team', source: 'espn', sourceId: '1', internalId: 'tm_a' },
      { entity: 'team', source: 'espn', sourceId: '2', internalId: 'tm_b' },
      {
        entity: 'player',
        source: 'espn',
        sourceId: '3916387',
        internalId: 'pl_1',
      },
      { entity: 'game', source: 'espn', sourceId: '401', internalId: 'gm_1' },
    ])
    state.schedule = [
      scheduled('399', '2026-10-10', 'final', { away: 17, home: 24 }),
      scheduled('401', DAY, 'live', { away: 0, home: 7 }),
      scheduled('402', '2026-10-15', 'final', { away: 20, home: 10 }),
    ]

    // A Kalshi link with an open Prediction on pl_1 (and so on tm_b), and
    // one settled; an ESPN league with pl_1 starting.
    await db.insert(schema.kalshiAccounts).values({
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
    const prediction = (id: string, status: string) => ({
      id,
      viewerId: 'u1',
      marketTicker: `KX-${id}`,
      kind: 'single',
      side: 'yes',
      title: 'Some Receiver 60+ yds',
      contracts: 10,
      cost: 4.5,
      status,
      openedAt: `${DAY}T12:00:00Z`,
      updatedAt: `${DAY}T12:00:00Z`,
    })
    await db
      .insert(schema.predictions)
      .values([
        prediction('u1~pr_1', 'open'),
        prediction('u1~pr_2', 'settled'),
      ] as never)
    await db.insert(schema.predictionLegs).values(
      ['u1~pr_1', 'u1~pr_2'].map((predictionId) => ({
        predictionId,
        position: 0,
        marketTicker: `KX-${predictionId}`,
        eventTicker: 'KX-EVENT',
        side: 'yes' as const,
        title: 'Some Receiver 60+ yds',
        gameId: 'gm_1',
        teamId: 'tm_b',
        playerId: 'pl_1',
      })),
    )
    await db.insert(schema.espnAccounts).values({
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
    await db.insert(schema.fantasyLeagues).values({
      id: 'u1~fl_1',
      viewerId: 'u1',
      sport: 'football',
      leagueId: '123',
      season: 2026,
      teamId: 1,
      name: 'Office League',
      teamName: 'Mine',
      matchup: MATCHUP,
      updatedAt: `${DAY}T12:00:00Z`,
    } as never)

    const { createToken } = await import('@/lib/agents/tokens')
    agentToken = (await createToken(db as never, 'u1', 'Grok')).token
    deviceToken = (
      await createToken(
        db as never,
        'u1',
        'Studio Mac',
        ['read'],
        NOW,
        'device',
      )
    ).token
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
  })

  describe('a Play', () => {
    it('answers what the web’s Play sheet reads', async () => {
      const native = checked(
        playDetailViewSchema,
        await json(await serve(get('/plays/it_2'))),
      )
      expect(native.item.id).toBe('it_2')
      expect(native.game.id).toBe('gm_1')
      expect(native.players).toEqual([
        {
          player: { id: 'pl_1', name: 'Some Receiver', role: 'receiver' },
          lines: [],
          headshotUrl: 'https://img/pl_1.png',
          team: expect.objectContaining({ id: 'tm_b', abbreviation: 'B' }),
        },
      ])
      const web = await serverFns(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        import('@/lib/games/server?tss-serverfn-split'),
      )
      expect(native).toEqual(
        await asWeb(web.getPlayDetail_createServerFn_handler, {
          playId: 'it_2',
        }),
      )
      await expectError(await serve(get('/plays/it_nope')), 404, 'not_found')
    })
  })

  describe('a Player', () => {
    it('answers the first load: the page, and the Viewer’s stake', async () => {
      const native = checked(
        playerScreenSchema,
        await json(await serve(get('/players/pl_1'))),
      )
      expect(native.player).toMatchObject({
        id: 'pl_1',
        name: 'Some Receiver',
        team: { id: 'tm_b', name: 'B' },
      })
      expect(native.items.map((i) => i.id)).toEqual(['it_2', 'it_1'])
      expect(native.predictions.map((p) => p.id)).toEqual(['u1~pr_1'])
      expect(native.fantasy).toEqual([
        {
          league: {
            id: 'u1~fl_1',
            sport: 'football',
            provider: 'espn',
            name: 'Office League',
            teamName: 'Mine',
          },
          side: 'mine',
          team: 'Mine',
          player: expect.objectContaining({ playerId: 'pl_1', starter: true }),
        },
      ])

      // The same as the web's reads and its sections' own filters.
      const players = await serverFns(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        import('@/lib/players/server?tss-serverfn-split'),
      )
      const predictionViews = await serverFns(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        import('@/lib/kalshi/predictionViews?tss-serverfn-split'),
      )
      const fantasy = await serverFns(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        import('@/lib/fantasy/server?tss-serverfn-split'),
      )
      const { predictions, fantasy: entries, rosters, ...page } = native
      expect(rosters).toEqual({ teams: [], unread: ['Office League'] })
      expect(page).toEqual(
        await asWeb(players.getPlayerPage_createServerFn_handler, {
          playerId: 'pl_1',
        }),
      )
      expect(predictions).toEqual(
        predictionsOn(
          (await asWeb(
            predictionViews.getPredictions_createServerFn_handler,
          )) as typeof predictions,
          { playerId: 'pl_1' },
        ),
      )
      expect(entries).toEqual(
        fantasyEntries(
          (await asWeb(fantasy.getFantasy_createServerFn_handler)) as never,
          'pl_1',
        ),
      )
    })

    it('pages their Plays as the web does', async () => {
      const before = `${DAY}T18:02:00Z`
      const native = checked(
        playerPageSchema,
        await json(
          await serve(
            get(`/players/pl_1/plays?before=${encodeURIComponent(before)}`),
          ),
        ),
      )
      expect(native.items.map((i) => i.id)).toEqual(['it_1'])
      expect(native.nextBefore).toBeNull()
      const players = await serverFns(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        import('@/lib/players/server?tss-serverfn-split'),
      )
      expect(native).toEqual(
        await asWeb(players.getPlayerPage_createServerFn_handler, {
          playerId: 'pl_1',
          before,
        }),
      )
    })

    it('answers their detail: the Source’s season and their Game now', async () => {
      const native = checked(
        playerDetailSchema,
        await json(await serve(get('/players/pl_1/detail'))),
      )
      expect(native.game?.id).toBe('gm_1')
      expect(native.line).toEqual([
        {
          title: 'Receiving',
          columns: ['REC', 'YDS', 'TD'],
          values: [3, 41, 1],
        },
      ])
      // Opponents named in full come back abbreviated.
      expect(native.overview?.recent[0]?.opponent).toBe('A')
      const detail = await serverFns(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        import('@/lib/players/detail?tss-serverfn-split'),
      )
      expect(native).toEqual(
        await asWeb(detail.getPlayerDetail_createServerFn_handler, {
          playerId: 'pl_1',
        }),
      )
    })

    it('says when there’s no such Player', async () => {
      for (const path of [
        '/players/pl_nope',
        '/players/pl_nope/plays',
        '/players/pl_nope/detail',
      ])
        await expectError(await serve(get(path)), 404, 'not_found')
      await expectError(
        await serve(get(`/players/pl_1/plays?before=${'x'.repeat(401)}`)),
        400,
        'bad_request',
      )
    })
  })

  describe('a League’s Standings', () => {
    it('answers them with our Teams, and the last ones when ESPN fails', async () => {
      const { clearStandings, readStandings } =
        await import('@/lib/standings/read')
      clearStandings()
      state.standingsFail = true
      await expectError(await serve(get('/standings/nfl')), 400, 'bad_request')
      clearStandings()
      state.standingsFail = false
      const s = checked(
        standingsSchema,
        await json(await serve(get('/standings/nfl'))),
      )
      expect(s.teams.map((t) => [t.key, t.teamId, t.name])).toEqual([
        ['2', 'tm_b', 'B'],
        ['99', null, 'Nobody'],
      ])
      state.standingsFail = true
      const later = Date.now() + 10 * 60_000
      expect(
        await readStandings(
          { db: state.db, env: state.env } as never,
          { league: 'nfl' },
          later,
        ),
      ).toEqual(s)
      expect((await serve(get('/standings/curling'))).status).toBe(400)
    })
  })

  describe('a Team', () => {
    it('answers the web’s Team page, with the Viewer’s Predictions on it', async () => {
      const native = checked(
        teamScreenSchema,
        await json(await serve(get('/teams/tm_b'))),
      )
      expect(native.team).toMatchObject({ id: 'tm_b', record: '1–1' })
      expect(
        native.games.map((g) => [g.sourceGameId, g.gameId, g.result]),
      ).toEqual([
        ['399', null, 'W'],
        ['402', null, 'L'],
        ['401', 'gm_1', null],
      ])
      expect(native.roster.map((p) => p.id)).toEqual(['pl_1'])
      expect(native.scheduleError).toBe(false)
      expect(native.predictions.map((p) => p.id)).toEqual(['u1~pr_1'])

      const teams = await serverFns(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        import('@/lib/teams/server?tss-serverfn-split'),
      )
      const { predictions, ...page } = native
      expect(page).toEqual(
        await asWeb(teams.getTeamPage_createServerFn_handler, {
          teamId: 'tm_b',
        }),
      )
      const predictionViews = await serverFns(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        import('@/lib/kalshi/predictionViews?tss-serverfn-split'),
      )
      expect(predictions).toEqual(
        predictionsOn(
          (await asWeb(
            predictionViews.getPredictions_createServerFn_handler,
          )) as typeof predictions,
          { teamId: 'tm_b' },
        ),
      )
    })

    it('still answers when the Source is down, saying so', async () => {
      state.scheduleFails = true
      try {
        const native = checked(
          teamScreenSchema,
          await json(await serve(get('/teams/tm_b'))),
        )
        expect(native.scheduleError).toBe(true)
        expect(native.games).toEqual([])
      } finally {
        state.scheduleFails = false
      }
    })

    it('opens one of its Games that isn’t stored yet', async () => {
      // A stored Game opens without a sync.
      expect(
        openedGameSchema.parse(
          await json(
            await serve(get(`/teams/tm_b/games/401?sportsDay=${DAY}`)),
          ),
        ),
      ).toEqual({ gameId: 'gm_1' })
      expect(state.syncs).toEqual([])

      // Too far back to backfill: refused without a sync.
      await expectError(
        await serve(get('/teams/tm_b/games/402?sportsDay=2025-01-01')),
        404,
        'not_found',
      )
      expect(state.syncs).toEqual([])

      expect(
        openedGameSchema.parse(
          await json(
            await serve(get('/teams/tm_b/games/402?sportsDay=2026-10-15')),
          ),
        ),
      ).toEqual({ gameId: 'gm_2' })
      expect(state.syncs).toEqual(['nfl:2026-10-15'])

      await expectError(
        await serve(get('/teams/tm_b/games/402')),
        400,
        'bad_request',
      )
      await expectError(
        await serve(get(`/teams/tm_b/games/not-a-number?sportsDay=${DAY}`)),
        400,
        'bad_request',
      )
      await expectError(
        await serve(get(`/teams/tm_nope/games/402?sportsDay=${DAY}`)),
        404,
        'not_found',
      )
    })

    it('says when there’s no such Team', async () => {
      await expectError(await serve(get('/teams/tm_nope')), 404, 'not_found')
    })
  })

  describe('the Follows search', () => {
    it('finds Teams and Players as the web’s search box does', async () => {
      const native = checked(
        followablesSchema,
        await json(await serve(get('/follows/search?q=Receiver'))),
      )
      // Players on a Team first.
      expect(native.map((f) => f.follow)).toEqual([
        { kind: 'player', playerId: 'pl_1' },
        { kind: 'player', playerId: 'pl_2' },
      ])
      expect(native[0]).toMatchObject({ detail: 'B · WR', league: 'nfl' })
      const viewer = await serverFns(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        import('@/lib/viewer/server?tss-serverfn-split'),
      )
      expect(native).toEqual(
        await asWeb(viewer.searchFollowables_createServerFn_handler, {
          q: 'Receiver',
        }),
      )
      await expectError(
        await serve(get('/follows/search?q=R')),
        400,
        'bad_request',
      )
      await expectError(await serve(get('/follows/search')), 400, 'bad_request')
    })

    it('lists every Team in some Leagues, for a first run', async () => {
      const native = checked(
        followablesSchema,
        await json(await serve(get('/follows/teams?leagues=nfl,nba'))),
      )
      expect(native.map((f) => f.label)).toEqual(['B', 'Team A Full Name'])
      const viewer = await serverFns(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        import('@/lib/viewer/server?tss-serverfn-split'),
      )
      expect(native).toEqual(
        await asWeb(viewer.leagueFollowables_createServerFn_handler, {
          leagues: ['nfl', 'nba'],
        }),
      )
      for (const query of ['', '?leagues=', '?leagues=xfl'])
        await expectError(
          await serve(get(`/follows/teams${query}`)),
          400,
          'bad_request',
        )
    })
  })

  describe('Alert levels', () => {
    it('reads and changes them as the web’s Alerts screen does', async () => {
      const push = await serverFns(
        // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
        import('@/lib/push/server?tss-serverfn-split'),
      )
      const before = alertLevelsSchema.parse(
        await json(await serve(get('/alerts'))),
      )
      expect(before).toEqual({
        following: 'scores',
        predictions: 'key',
        fantasy: 'key',
      })
      expect(before).toEqual(
        await asWeb(push.getAlertLevels_createServerFn_handler),
      )

      const levels = {
        following: 'finals',
        predictions: 'off',
        fantasy: 'mine',
      }
      const key = crypto.randomUUID()
      const headers = { ...bearer(deviceToken), 'idempotency-key': key }
      const saved = alertLevelsSchema.parse(
        await json(await serve(post('/alerts', levels, headers))),
      )
      expect(saved).toEqual(levels)
      expect(
        await json(await serve(get('/alerts', bearer(deviceToken)))),
      ).toEqual(levels)
      expect(await asWeb(push.getAlertLevels_createServerFn_handler)).toEqual(
        levels,
      )

      // A retry with its key answers the same, without acting again.
      const replay = await serve(post('/alerts', levels, headers))
      expect(replay.headers.get('idempotent-replayed')).toBe('true')
      expect(await replay.json()).toEqual(levels)

      // The web's own action answers alike.
      const back = { following: 'scores', predictions: 'key', fantasy: 'key' }
      expect(
        await asWeb(push.setAlertLevels_createServerFn_handler, back),
      ).toEqual(
        alertLevelsSchema.parse(await json(await serve(post('/alerts', back)))),
      )
    })

    it('takes a change only from a Mac with `account`, with a key', async () => {
      const levels = { following: 'off', predictions: 'off', fantasy: 'off' }
      await expectError(
        await serve(
          post('/alerts', levels, {
            ...bearer(agentToken),
            'idempotency-key': crypto.randomUUID(),
          }),
        ),
        403,
        'forbidden',
      )
      await expectError(
        await serve(
          post('/alerts', levels, {
            ...cookie,
            'idempotency-key': crypto.randomUUID(),
          }),
        ),
        403,
        'forbidden',
      )
      await expectError(
        await serve(post('/alerts', levels, bearer(deviceToken))),
        400,
        'bad_request',
      )
      await expectError(
        await serve(post('/alerts', { ...levels, fantasy: 'loud' })),
        400,
        'bad_request',
      )
      await expectError(
        await serve(post('/alerts', { following: 'off' })),
        400,
        'bad_request',
      )
      // None of those changed anything.
      expect(await json(await serve(get('/alerts')))).toEqual({
        following: 'scores',
        predictions: 'key',
        fantasy: 'key',
      })
    })
  })

  it('serves its reads by GET only', async () => {
    for (const path of [
      '/plays/it_1',
      '/players/pl_1',
      '/players/pl_1/plays',
      '/players/pl_1/detail',
      '/teams/tm_b',
      '/teams/tm_b/games/401',
      '/standings/nfl',
      '/follows/search',
      '/follows/teams',
    ]) {
      const res = await serve(post(path, {}))
      expect(res.status, path).toBe(405)
      expect(res.headers.get('allow'), path).toBe('GET')
    }
  })
})
