/**
 * Actions from native over /api/v1 (docs/adr/0013, "Actions from native"),
 * end to end in process: the real migrations on Bun's in-memory SQLite,
 * real device tokens, Requests. Kalshi, ESPN and the key vault are
 * stand-ins: nothing leaves the process. Covers scopes, Idempotency-Key
 * replays and double submits, cash-out quotes (expiry, a moved price),
 * roster moves, Agents' trade approvals, the record of which Mac acted,
 * and that the web's server functions and /api/v1 answer alike. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { runWithStartContext } from '@tanstack/start-storage-context'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { CloudflareEnv } from '@/lib/db'
import type * as Db from '@/lib/db'
import type * as KalshiClient from '@/lib/kalshi/client'
import type * as Orders from '@/lib/kalshi/orders'
import type * as FantasyClient from '@/lib/fantasy/client'
import type * as Vault from '@/lib/kalshi/vault'
import type { WireLeague } from '@/lib/fantasy/matchup'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import {
  apiErrorSchema,
  cashOutQuoteSchema,
  cashOutViewSchema,
  fantasyLineupSchema,
  fantasyMoveSchema,
  fantasyPlayersSchema,
  followsSchema,
  leagueSettingsSchema,
  lineupChangeSchema,
  moveOptionsSchema,
  priceDisplaySchema,
  tradeDecisionSchema,
  tradingSchema,
} from '@/lib/api/schemas'
import { cashOuts, fantasyMoves } from '@/lib/db/schema'

type ServerFn = (opts: { data?: unknown }) => Promise<{
  result?: unknown
  error?: unknown
}>

const state = vi.hoisted(() => ({
  db: null as unknown,
  env: null as unknown,
  market: {} as Record<string, unknown>,
  /** Kalshi doesn't answer a market read. */
  marketDown: false,
  position: 120,
  placed: [] as Array<{ ticker: string; o: Record<string, unknown> }>,
  quotes: [] as Array<Record<string, unknown>>,
  after: null as Array<Record<string, unknown>> | null,
  fills: [] as Array<Record<string, unknown>>,
  puts: [] as Array<string>,
  league: null as unknown,
  espnPosts: [] as Array<unknown>,
  available: [] as Array<Record<string, unknown>>,
  syncs: 0,
  /** The kinds of error reported. */
  reported: [] as Array<string>,
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
  getDb: () => state.db,
  getCloudflareEnv: () => state.env,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: (_env: unknown, kind: string) => {
    state.reported.push(kind)
    return Promise.resolve()
  },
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
vi.mock('@/lib/kalshi/vault', async (original) => ({
  ...(await original<typeof Vault>()),
  unseal: (_key: string, sealed: { ciphertext: string }) =>
    Promise.resolve(sealed.ciphertext),
  isLegacy: () => false,
}))
vi.mock('@/lib/kalshi/keys', () => ({
  importSigningKey: () => Promise.resolve({ type: 'ed25519' }),
}))
vi.mock('@/lib/kalshi/account', () => ({
  loadAccount: () => Promise.resolve({ keyId: 'read-key', signer: {} }),
}))
vi.mock('@/lib/kalshi/client', async (original) => {
  const { KalshiError } = await original<typeof KalshiClient>()
  return {
    KalshiError,
    market: (_a: unknown, ticker: string) =>
      state.marketDown
        ? Promise.reject(new Error('Kalshi timed out'))
        : Promise.resolve({
            ticker,
            status: 'active',
            yes_bid_dollars: '0.6100',
            no_bid_dollars: '0.3700',
            ...state.market,
          }),
    positionIn: () => Promise.resolve(state.position),
    event: () => Promise.resolve(null),
    signedGet: (_a: unknown, path: string) => {
      if (path.startsWith('/communications/rfqs?'))
        return Promise.resolve({ rfqs: [] })
      if (path.startsWith('/communications/quotes?'))
        return Promise.resolve({
          quotes: path.endsWith('&status=open')
            ? state.quotes
            : (state.after ?? state.quotes),
        })
      if (path.startsWith('/portfolio/orders'))
        return Promise.resolve({ orders: [] })
      return Promise.resolve({ fills: state.fills })
    },
    signedPost: () => Promise.resolve({ id: 'rfq-1' }),
    signedPut: (_a: unknown, path: string) => {
      state.puts.push(path)
      return Promise.resolve({})
    },
    signedDelete: () => Promise.resolve({}),
  }
})
vi.mock('@/lib/kalshi/orders', async (original) => ({
  ...(await original<typeof Orders>()),
  placeOrder: async (
    _account: unknown,
    ticker: string,
    o: { count: number; limitCents: number },
  ) => {
    state.placed.push({ ticker, o })
    // A beat, so two requests at once really overlap.
    await new Promise((r) => setTimeout(r, 5))
    return { orderId: 'ord-1', filled: o.count, avgPrice: 0.6, fees: 2.02 }
  },
}))
vi.mock('@/lib/fantasy/client', async (original) => ({
  ...(await original<typeof FantasyClient>()),
  leagueRosters: () => Promise.resolve(state.league),
  leagueLineup: () => Promise.resolve(LINEUP),
  availablePlayers: () => Promise.resolve(state.available),
  // No pro schedule: Players have no next Game (and nothing leaves the process).
  proSchedule: () => Promise.reject(new Error('offline')),
  quickSchedule: () => Promise.resolve(null),
  postMove: (...args: Array<unknown>) => {
    state.espnPosts.push(args[4])
    return Promise.resolve({ status: 200, body: { status: 'EXECUTED' } })
  },
}))

const BASE = 'https://sportsline.dev'
const SINGLE = 'KXNFLGAME-26NOV26KCBUF-KC'
const COMBO = 'KXMVENFLSGL-26NOV26-ABC'
const LEAGUE_ID = 'u1~basketball~7'
const env = {
  DB: {},
  KALSHI_ENCRYPTION_KEY: 'k',
  ESPN_ENCRYPTION_KEY: 'k',
  VIEWER_SYNC: {
    idFromName: (viewerId: string) => viewerId,
    get: () => ({
      start: () => {
        state.syncs++
        return Promise.resolve()
      },
      hitRate: () => Promise.resolve(0),
    }),
  },
} as unknown as CloudflareEnv
state.env = env

const entry = (id: number, name: string) => ({
  playerPoolEntry: { player: { id, fullName: name } },
})
const LEAGUE: WireLeague = {
  scoringPeriodId: 40,
  teams: [
    {
      id: 3,
      owners: ['{ABCD}'],
      roster: {
        entries: [entry(22, 'Jordan Clarkson'), entry(23, 'Bench Guy')],
      },
    },
    { id: 4, owners: ['{OTHER}'], roster: { entries: [entry(33, 'Taken')] } },
  ],
}

/** The Viewer's roster as a Lineup to set: one starter, one on the bench. */
const place = (id: number, slot: number, locked = false) => ({
  lineupSlotId: slot,
  playerPoolEntry: {
    lineupLocked: locked,
    player: { id, fullName: `P${id}`, eligibleSlots: [0, 11, 12] },
  },
})
const LINEUP: WireLeague = {
  status: { latestScoringPeriod: 40, finalScoringPeriod: 167 },
  settings: {
    rosterSettings: { lineupSlotCounts: { 0: 1, 11: 1, 12: 2 } },
  },
  teams: [
    {
      id: 3,
      owners: ['{ABCD}'],
      roster: {
        entries: [place(22, 0), place(23, 12), place(24, 12, true)],
      },
    },
  ],
}

/** ESPN's free agents and waiver Players, most rostered first. */
const AVAILABLE = [
  {
    id: 12,
    status: 'WAIVERS',
    player: {
      id: 12,
      fullName: 'Waiver Guard',
      proTeamId: 1,
      defaultPositionId: 1,
      ownership: { percentOwned: 61.2, percentChange: -3 },
      stats: [
        {
          statSourceId: 0,
          statSplitTypeId: 0,
          appliedTotal: 300,
          appliedAverage: 20,
        },
      ],
    },
  },
  {
    id: 11,
    status: 'FREEAGENT',
    player: {
      id: 11,
      fullName: 'Keegan Murray',
      proTeamId: 23,
      defaultPositionId: 3,
      ownership: { percentOwned: 44.4, percentChange: 5.5 },
      stats: [
        {
          statSourceId: 0,
          statSplitTypeId: 0,
          appliedTotal: 410,
          appliedAverage: 27.3,
        },
      ],
    },
  },
  {
    id: 14,
    status: 'FREEAGENT',
    player: {
      id: 14,
      fullName: 'Deep Bench',
      proTeamId: 5,
      defaultPositionId: 1,
      ownership: { percentOwned: 2, percentChange: 0.4 },
    },
  },
  // ESPN still places this one on a team: left out.
  {
    id: 33,
    onTeamId: 4,
    status: 'ONTEAM',
    player: { id: 33, fullName: 'Taken' },
  },
]

const uuid = () => crypto.randomUUID()
const cookie = { cookie: 'session=good' }

let device = { id: '', token: '' }
let agent = { id: '', token: '' }
let sqlite: {
  run: (sql: string) => void
  query: (sql: string) => { all: () => Array<Record<string, unknown>> }
}

function call(
  method: string,
  path: string,
  {
    token = device.token,
    body,
    key = uuid(),
    headers = {},
  }: {
    token?: string | null
    body?: unknown
    key?: string | null
    headers?: Record<string, string>
  } = {},
) {
  return new Request(`${BASE}/api/v1${path}`, {
    method,
    headers: {
      ...(token ? { authorization: `Bearer ${token}` } : {}),
      ...(key && method === 'POST' ? { 'idempotency-key': key } : {}),
      ...(body === undefined ? {} : { 'content-type': 'application/json' }),
      ...headers,
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
}

/** Run a web server function as the cookie's Viewer, as the app would. */
async function asWeb(fn: ServerFn, data?: unknown) {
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

async function provider(module: string): Promise<Record<string, ServerFn>> {
  switch (module) {
    case 'agents':
      // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
      return import('@/lib/agents/server?tss-serverfn-split')
    case 'viewer':
      // @ts-expect-error As above.
      return import('@/lib/viewer/server?tss-serverfn-split')
    case 'cashOut':
      // @ts-expect-error As above.
      return import('@/lib/kalshi/cashOutServer?tss-serverfn-split')
    default:
      // @ts-expect-error As above.
      return import('@/lib/fantasy/server?tss-serverfn-split')
  }
}

/** D1 fails the next insert into `failing` (and only that one). */
function writeFailsOnce(failing: unknown) {
  const db = state.db as { insert: (table: unknown) => unknown }
  const insert = db.insert.bind(db)
  db.insert = (table) => {
    if (table !== failing) return insert(table)
    db.insert = insert
    throw new Error('D1_ERROR: Network connection lost.')
  }
}

async function errorOf(res: Response) {
  return apiErrorSchema.parse(await res.json()).error
}

describe.skipIf(!isBun)('/api/v1 actions', () => {
  let serveApiV1: typeof ServeApiV1
  const serve = (req: Request) => serveApiV1(req, env)

  /** Switch a Mac's opt-ins as the Agents page does, behind the session. */
  async function allow(change: { trade?: boolean; roster?: boolean }) {
    const agents = await provider('agents')
    const res = await asWeb(agents.setMacAppScopes_createServerFn_handler, {
      id: device.id,
      ...change,
    })
    expect(res.error).toBeUndefined()
    return res.result
  }

  beforeEach(async () => {
    const fresh = await sqliteDb()
    sqlite = fresh.sqlite as never
    state.db = fresh.db
    Object.assign(state, {
      market: {},
      marketDown: false,
      position: 120,
      placed: [],
      quotes: [],
      after: null,
      fills: [],
      puts: [],
      league: structuredClone(LEAGUE),
      espnPosts: [],
      available: structuredClone(AVAILABLE),
      syncs: 0,
      reported: [],
    })
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','Viewer','v@example.com',1,0,0),('u2','Other','o@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO teams (id, league, name, abbreviation) VALUES ('tm_a','nfl','A','A'),('tm_b','nfl','B','B')",
    )
    sqlite.run(
      "INSERT INTO games (id, league, sports_day, starts_at, status, away_team_id, home_team_id, updated_at) VALUES ('gm_1','nfl','2026-10-17','2026-10-17T17:00:00Z','final','tm_a','tm_b','')",
    )
    sqlite.run(
      "INSERT INTO timeline_items (id, game_id, item_key, league, sports_day, away_team_id, home_team_id, kind, sequence, occurred_at, segment_label, away_score, home_score, description, significance, status, players) VALUES ('it_1','gm_1','k1','nfl','2026-10-17','tm_a','tm_b','play',1,'2026-10-17T18:00:00Z','Q1',0,0,'Touchdown','scoring','active','[]')",
    )
    sqlite.run(
      "INSERT INTO kalshi_trade_keys (viewer_id,key_id,key_type,key_ciphertext,key_iv,scopes,max_order_dollars,max_daily_dollars,connected_at) VALUES ('u1','trade-key','ed25519','PEM','i','[\"read\",\"write::trade\"]',25,100,'2026-11-01T00:00:00Z')",
    )
    sqlite.run(
      `INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('u1~p1','u1','${SINGLE}','single','yes','Chiefs to win',120,62.4,'open','2026-11-26T20:00:00Z','2026-11-26T20:00:00Z'), ('u1~p2','u1','${COMBO}','combo','yes','Kelce 60+ · Over 47.5',20,2.6,'open','2026-11-26T20:00:00Z','2026-11-26T20:00:00Z')`,
    )
    sqlite.run(
      "INSERT INTO espn_accounts (viewer_id,swid_ciphertext,swid_iv,s2_ciphertext,s2_iv,status,connected_at,moves_enabled) VALUES ('u1','ABCD','i','s2','i','ok','2026-10-01T00:00:00Z',1)",
    )
    sqlite.run(
      `INSERT INTO fantasy_leagues (id,viewer_id,sport,league_id,season,team_id,name,updated_at) VALUES ('${LEAGUE_ID}','u1','basketball','7',2027,3,'Office','x')`,
    )
    const { createToken } = await import('@/lib/agents/tokens')
    device = await createToken(
      fresh.db as never,
      'u1',
      'Studio Mac',
      ['read', 'trade'],
      new Date(),
      'device',
    )
    agent = await createToken(fresh.db as never, 'u1', 'Grok', [
      'read',
      'trade',
    ])
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
  })

  describe('scopes', () => {
    it('gives a new Mac read and account, nothing more', async () => {
      const [row] = sqlite
        .query(`SELECT scopes FROM api_tokens WHERE id = '${device.id}'`)
        .all()
      expect(JSON.parse(row!.scopes as string)).toEqual(['read', 'account'])

      const follow = await serve(
        call('POST', '/follows', {
          body: { kind: 'team', target: 'tm_a', following: true },
        }),
      )
      expect(follow.status).toBe(200)
      expect(
        followsSchema.parse(await follow.json()).map((f) => f.follow),
      ).toEqual([{ kind: 'team', teamId: 'tm_a' }])
    })

    it('answers 403 missing_scope, naming the scope, for money and rosters', async () => {
      const quote = await serve(
        call('POST', '/predictions/u1~p1/cash-out/quote', { body: {} }),
      )
      expect(quote.status).toBe(403)
      expect(await errorOf(quote)).toMatchObject({
        code: 'missing_scope',
        scope: 'trade',
      })
      for (const [method, path] of [
        ['GET', '/trades'],
        ['GET', '/cash-outs/00000000-0000-4000-8000-000000000001'],
        ['POST', '/trades/tp1/approve'],
      ]) {
        const res = await serve(call(method!, path!, { body: {} }))
        expect((await errorOf(res)).scope, path).toBe('trade')
      }
      const moves = await serve(call('GET', `/fantasy/${LEAGUE_ID}/moves`))
      expect(moves.status).toBe(403)
      expect(await errorOf(moves)).toMatchObject({
        code: 'missing_scope',
        scope: 'roster',
      })
      expect(state.placed).toHaveLength(0)
      expect(state.espnPosts).toHaveLength(0)
    })

    it('tells the app its own device and scopes, as they change', async () => {
      const own = async (token?: string) =>
        (
          (await (
            await serve(call('GET', '/viewer', token ? { token } : {}))
          ).json()) as { device: unknown }
        ).device
      expect(await own()).toEqual({
        name: 'Studio Mac',
        scopes: ['read', 'account'],
      })
      await allow({ trade: true })
      expect(await own()).toEqual({
        name: 'Studio Mac',
        scopes: ['read', 'account', 'trade'],
      })
      // An Agent isn't a device, whatever its token holds.
      expect(await own(agent.token)).toBeNull()
    })

    it('signs its own device out, and no other', async () => {
      const { createToken, verifyToken } = await import('@/lib/agents/tokens')
      const other = await createToken(
        state.db as never,
        'u1',
        'iPhone',
        ['read'],
        new Date(),
        'device',
      )
      const key = crypto.randomUUID()
      const out = await serve(call('POST', '/sign-out', { key }))
      expect(out.status).toBe(204)
      // At once, and the same for a retry: signed out is signed out.
      expect((await serve(call('GET', '/viewer'))).status).toBe(401)
      expect((await serve(call('POST', '/sign-out', { key }))).status).toBe(401)
      for (const token of [other.token, agent.token])
        expect(await verifyToken(state.db as never, token)).not.toBeNull()

      // Not an Agent's to use, nor the web's session.
      const refused = await serve(
        call('POST', '/sign-out', { token: agent.token }),
      )
      expect(refused.status).toBe(403)
      expect(await verifyToken(state.db as never, agent.token)).not.toBeNull()
    })

    it('lets the Viewer switch trade and roster on per Mac, from the session only', async () => {
      expect(await allow({ trade: true })).toEqual(['read', 'account', 'trade'])
      const quote = await serve(
        call('POST', '/predictions/u1~p1/cash-out/quote', { body: {} }),
      )
      expect(quote.status).toBe(200)
      expect(
        (await serve(call('GET', `/fantasy/${LEAGUE_ID}/moves`))).status,
      ).toBe(403)

      expect(await allow({ roster: true, trade: false })).toEqual([
        'read',
        'account',
        'roster',
      ])
      expect(
        (await serve(call('GET', `/fantasy/${LEAGUE_ID}/moves`))).status,
      ).toBe(200)
      expect(
        (
          await serve(
            call('POST', '/predictions/u1~p1/cash-out/quote', { body: {} }),
          )
        ).status,
      ).toBe(403)
    })

    it('never lets a device grant itself a scope', async () => {
      // There is no /api/v1 route that touches tokens…
      for (const path of ['/tokens', `/tokens/${device.id}`, '/scopes']) {
        const res = await serve(
          call('POST', path, { body: { id: device.id, trade: true } }),
        )
        expect(res.status, path).toBe(404)
      }
      // …and the Agents page's server function wants the session: a
      // device token alone is signed out there.
      const agents = await provider('agents')
      const { serverRequestContext } = await import('@/lib/db')
      const asDevice = await runWithStartContext(
        {
          getRouter: () => ({}) as never,
          request: new Request(`${BASE}/`),
          startOptions: {},
          contextAfterGlobalMiddlewares: {},
          executedRequestMiddlewares: new Set(),
          handlerType: 'serverFn',
        },
        () =>
          serverRequestContext.run(
            {
              headers: new Headers({ authorization: `Bearer ${device.token}` }),
              env,
            },
            () =>
              agents.setMacAppScopes_createServerFn_handler({
                data: { id: device.id, trade: true },
              }),
          ),
      ).catch((error: unknown) => ({ error }))
      expect(asDevice.error).toBeTruthy()
      const [row] = sqlite
        .query(`SELECT scopes FROM api_tokens WHERE id = '${device.id}'`)
        .all()
      expect(JSON.parse(row!.scopes as string)).toEqual(['read', 'account'])

      // Only Mac apps have switches: an Agent's token, or someone else's, isn't one.
      const { setDeviceScopes } = await import('@/lib/agents/tokens')
      expect(
        await setDeviceScopes(state.db as never, 'u1', agent.id, {
          trade: true,
        }),
      ).toBeNull()
      expect(
        await setDeviceScopes(state.db as never, 'u2', device.id, {
          trade: true,
        }),
      ).toBeNull()
    })

    it('keeps an Agent’s token and the session cookie to reads', async () => {
      const asAgent = await serve(
        call('POST', '/predictions/u1~p1/cash-out/quote', {
          token: agent.token,
          body: {},
        }),
      )
      expect(asAgent.status).toBe(403)
      expect((await errorOf(asAgent)).code).toBe('forbidden')
      expect(
        (await serve(call('GET', '/me', { token: agent.token }))).status,
      ).toBe(200)

      const asCookie = await serve(
        call('POST', '/follows', {
          token: null,
          headers: cookie,
          body: { kind: 'team', target: 'tm_a', following: true },
        }),
      )
      expect(asCookie.status).toBe(403)
      expect((await errorOf(asCookie)).code).toBe('forbidden')
      expect(sqlite.query('SELECT * FROM follows').all()).toHaveLength(0)
    })
  })

  describe('Idempotency-Key', () => {
    it('is required on every POST', async () => {
      const res = await serve(
        call('POST', '/follows', {
          key: null,
          body: { kind: 'team', target: 'tm_a', following: true },
        }),
      )
      expect(res.status).toBe(400)
      expect((await errorOf(res)).message).toMatch(/^Idempotency-Key/)
      expect(sqlite.query('SELECT * FROM follows').all()).toHaveLength(0)
    })

    it('replays the first answer to a retry, without acting again', async () => {
      await allow({ trade: true })
      const quote = cashOutQuoteSchema.parse(
        await (
          await serve(
            call('POST', '/predictions/u1~p1/cash-out/quote', {
              body: { count: 10 },
            }),
          )
        ).json(),
      )
      const key = uuid()
      const body = {
        cashOutId: quote.cashOutId,
        quoteId: quote.quote!.quoteId,
        minProceeds: quote.quote!.minProceeds,
      }
      const first = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(first.status).toBe(200)
      const sold = cashOutViewSchema.parse(await first.json())
      expect(sold).toMatchObject({ status: 'filled', filledCount: 10 })

      const again = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(again.status).toBe(200)
      expect(again.headers.get('idempotent-replayed')).toBe('true')
      expect(await again.json()).toEqual(sold)
      expect(state.placed).toHaveLength(1)

      // The same key for something else is a mistake, not a replay.
      const other = await serve(
        call('POST', '/predictions/u1~p1/cash-out', {
          key,
          body: { ...body, minProceeds: 1 },
        }),
      )
      expect(other.status).toBe(422)
      expect((await errorOf(other)).code).toBe('idempotency_mismatch')

      // A fresh key for the same quote still can't sell it twice.
      const resend = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { body }),
      )
      expect(resend.status).toBe(400)
      expect((await errorOf(resend)).message).toMatch(/already sent/)
      expect(state.placed).toHaveLength(1)
    })

    it('runs a double submit once', async () => {
      await allow({ trade: true })
      const quote = cashOutQuoteSchema.parse(
        await (
          await serve(
            call('POST', '/predictions/u1~p1/cash-out/quote', { body: {} }),
          )
        ).json(),
      )
      const key = uuid()
      const body = {
        cashOutId: quote.cashOutId,
        quoteId: quote.quote!.quoteId,
        minProceeds: quote.quote!.minProceeds,
      }
      const [a, b] = await Promise.all([
        serve(call('POST', '/predictions/u1~p1/cash-out', { key, body })),
        serve(call('POST', '/predictions/u1~p1/cash-out', { key, body })),
      ])
      expect([a.status, b.status].sort()).toEqual([200, 409])
      const busy = a.status === 409 ? a : b
      expect((await errorOf(busy)).code).toBe('idempotency_in_progress')
      expect(busy.headers.get('retry-after')).toBe('1')
      expect(state.placed).toHaveLength(1)

      // Once it's done, the retry gets its answer.
      const retry = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(retry.headers.get('idempotent-replayed')).toBe('true')
      expect(cashOutViewSchema.parse(await retry.json()).status).toBe('filled')
    })

    /** A single quoted for 10, and the cash-out body that takes it. */
    async function singleSale() {
      await allow({ trade: true })
      const quote = cashOutQuoteSchema.parse(
        await (
          await serve(
            call('POST', '/predictions/u1~p1/cash-out/quote', {
              body: { count: 10 },
            }),
          )
        ).json(),
      )
      return {
        cashOutId: quote.cashOutId,
        quoteId: quote.quote!.quoteId,
        minProceeds: quote.quote!.minProceeds,
      }
    }

    /** As if the Worker died before keeping its answer, 3 minutes ago. */
    const workerDied = (key: string) =>
      sqlite.run(
        `UPDATE api_idempotency SET status = 'pending', response_status = NULL, response_body = NULL, created_at = '${new Date(Date.now() - 3 * 60_000).toISOString()}' WHERE key = '${key}'`,
      )

    it('answers a run cut short after sending with the cash out as it stands, never sending again', async () => {
      const body = await singleSale()
      const key = uuid()
      expect(
        (
          await serve(
            call('POST', '/predictions/u1~p1/cash-out', { key, body }),
          )
        ).status,
      ).toBe(200)
      // Kalshi's answer never landed: the record still says placing.
      workerDied(key)
      sqlite.run(
        `UPDATE cash_outs SET status = 'placing', order_id = NULL, filled_count = NULL WHERE id = '${body.cashOutId}'`,
      )
      const retry = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(retry.status).toBe(200)
      expect(cashOutViewSchema.parse(await retry.json())).toMatchObject({
        id: body.cashOutId,
        status: 'placing',
      })
      expect(state.placed).toHaveLength(1)

      // Settled later: a retry now replays the answer the takeover kept.
      const again = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(again.headers.get('idempotent-replayed')).toBe('true')

      // An older build kept the guard's refusal: replayed as the record.
      sqlite.run(
        `UPDATE cash_outs SET status = 'filled', filled_count = 10 WHERE id = '${body.cashOutId}'`,
      )
      sqlite.run(
        `UPDATE api_idempotency SET status = 'done', response_status = 400, response_body = '{"error":{"code":"bad_request","message":"This cash out was already sent."}}' WHERE key = '${key}'`,
      )
      const legacy = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(legacy.status).toBe(200)
      expect(legacy.headers.get('idempotent-replayed')).toBe('true')
      expect(cashOutViewSchema.parse(await legacy.json())).toMatchObject({
        status: 'filled',
        filledCount: 10,
      })
      expect(state.placed).toHaveLength(1)
    })

    it('answers a taken-over approval with the proposal as it stands', async () => {
      await allow({ trade: true })
      const now = Date.now()
      sqlite.run(
        `INSERT INTO trade_proposals (id,viewer_id,token_id,agent_name,market_ticker,market_title,side,action,count,limit_cents,max_cost_dollars,status,created_at,expires_at) VALUES ('tp1','u1','${agent.id}','Grok','${SINGLE}','Chiefs to win','yes','buy',10,60,6.5,'pending','${new Date(now).toISOString()}','${new Date(now + 600_000).toISOString()}')`,
      )
      const key = uuid()
      expect(
        (await serve(call('POST', '/trades/tp1/approve', { key }))).status,
      ).toBe(200)
      workerDied(key)
      const retry = await serve(call('POST', '/trades/tp1/approve', { key }))
      expect(retry.status).toBe(200)
      expect(tradeDecisionSchema.parse(await retry.json())).toMatchObject({
        id: 'tp1',
        status: 'filled',
      })
      expect(state.placed).toHaveLength(1)
    })

    it('lets a retry with the same key run again when Kalshi didn’t answer', async () => {
      const body = await singleSale()
      const key = uuid()
      state.marketDown = true
      const down = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(down.status).toBe(400)
      expect((await errorOf(down)).message).toMatch(/Kalshi didn’t answer/)
      expect(state.placed).toHaveLength(0)

      state.marketDown = false
      const retry = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(retry.status).toBe(200)
      expect(retry.headers.get('idempotent-replayed')).toBeNull()
      expect(cashOutViewSchema.parse(await retry.json())).toMatchObject({
        status: 'filled',
        filledCount: 10,
      })
      expect(state.placed).toHaveLength(1)
    })

    it('hands the key back when the cash out couldn’t be recorded, rather than replay "already sent"', async () => {
      const body = await singleSale()
      const key = uuid()
      writeFailsOnce(cashOuts)
      const failed = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(failed.status).toBe(400)
      const error = await errorOf(failed)
      expect(error.message).toMatch(/nothing was sent/)
      expect(error.message).not.toMatch(/already sent/)
      expect(state.placed).toHaveLength(0)
      expect(sqlite.query('SELECT * FROM cash_outs').all()).toHaveLength(0)

      // Not kept: the retry with the same key runs, and sells once.
      const retry = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(retry.status).toBe(200)
      expect(retry.headers.get('idempotent-replayed')).toBeNull()
      expect(cashOutViewSchema.parse(await retry.json())).toMatchObject({
        id: body.cashOutId,
        status: 'filled',
        filledCount: 10,
      })
      expect(state.placed).toHaveLength(1)
    })

    it('keeps a moved price the answer for its key', async () => {
      const body = await singleSale()
      const key = uuid()
      state.market = { yes_bid_dollars: '0.5000' }
      const moved = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(moved.status).toBe(409)
      expect((await errorOf(moved)).code).toBe('price_moved')

      state.market = {}
      const retry = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { key, body }),
      )
      expect(retry.status).toBe(409)
      expect(retry.headers.get('idempotent-replayed')).toBe('true')
      expect((await errorOf(retry)).code).toBe('price_moved')
      expect(state.placed).toHaveLength(0)
    })

    it('replays an answer for 24 hours, then forgets it', async () => {
      const key = uuid()
      const body = { kind: 'team', target: 'tm_a', following: true }
      expect(
        (await serve(call('POST', '/follows', { key, body }))).status,
      ).toBe(200)
      sqlite.run(
        `UPDATE api_idempotency SET created_at = '${new Date(Date.now() - 25 * 3_600_000).toISOString()}'`,
      )
      const later = await serve(call('POST', '/follows', { key, body }))
      expect(later.status).toBe(200)
      expect(later.headers.get('idempotent-replayed')).toBeNull()
    })
  })

  describe('cash out', () => {
    beforeEach(() => allow({ trade: true }))

    async function quoteSingle(count?: number) {
      const res = await serve(
        call('POST', '/predictions/u1~p1/cash-out/quote', {
          body: count ? { count } : {},
        }),
      )
      expect(res.status).toBe(200)
      return cashOutQuoteSchema.parse(await res.json())
    }

    it('refuses input it can’t read as the client’s mistake, not Kalshi’s', async () => {
      const q = await quoteSingle()
      const sell = {
        cashOutId: q.cashOutId,
        quoteId: q.quote!.quoteId,
        minProceeds: q.quote!.minProceeds,
      }
      const quotePath = '/predictions/u1~p1/cash-out/quote'
      const sellPath = '/predictions/u1~p1/cash-out'
      const longId = 'p'.repeat(401)
      for (const [method, path, body, names] of [
        ['POST', quotePath, { count: 0 }, 'count'],
        ['POST', quotePath, { count: -5 }, 'count'],
        ['POST', quotePath, { count: 'all' }, 'count'],
        ['POST', quotePath, { count: 1_000_001 }, 'count'],
        ['POST', `/predictions/${longId}/cash-out/quote`, {}, ''],
        ['POST', sellPath, { ...sell, cashOutId: 'nope' }, 'cashOutId'],
        ['POST', sellPath, { ...sell, quoteId: '' }, 'quoteId'],
        ['POST', sellPath, { ...sell, minProceeds: 0 }, 'minProceeds'],
        ['POST', sellPath, {}, 'cashOutId'],
        ['POST', `/predictions/${longId}/cash-out`, sell, ''],
        ['GET', '/cash-outs/nope', undefined, ''],
        ['POST', '/cash-outs/nope/cancel', {}, ''],
      ] as const) {
        const res = await serve(call(method, path, { body }))
        const label = `${method} ${path.slice(0, 40)} ${JSON.stringify(body)}`
        expect(res.status, label).toBe(400)
        const error = await errorOf(res)
        expect(error.code, label).toBe('bad_request')
        expect(error.message, label).toContain(names)
        expect(error.message, label).not.toContain('Kalshi')
      }
      expect(state.reported).toEqual([])
      expect(state.placed).toHaveLength(0)
      expect(state.quotes).toHaveLength(0)

      // Kalshi's own trouble still says so, and is reported.
      state.marketDown = true
      const down = await serve(call('POST', quotePath, { body: {} }))
      expect((await errorOf(down)).message).toContain('Kalshi didn’t answer')
      expect(state.reported).toEqual(['cash-out'])
      expect(state.placed).toHaveLength(0)
    })

    it('quotes a single at its best bid, with the order’s worst price 2¢ under', async () => {
      const q = await quoteSingle()
      expect(q).toMatchObject({
        kind: 'single',
        side: 'yes',
        count: 120,
        error: null,
        quote: {
          price: 0.61,
          limitPrice: 0.59,
          gross: 73.2,
          minProceeds: 70.8,
        },
      })
      expect(Date.parse(q.expiresAt) - Date.now()).toBeLessThanOrEqual(30_000)
      expect(state.placed).toHaveLength(0)
    })

    it('sells at the worst price minProceeds sets, and records the Mac', async () => {
      const q = await quoteSingle(10)
      const res = await serve(
        call('POST', '/predictions/u1~p1/cash-out', {
          body: {
            cashOutId: q.cashOutId,
            quoteId: q.quote!.quoteId,
            minProceeds: q.quote!.minProceeds,
          },
        }),
      )
      expect(res.status).toBe(200)
      expect(state.placed).toEqual([
        {
          ticker: SINGLE,
          o: { side: 'yes', action: 'sell', count: 10, limitCents: 59 },
        },
      ])
      const [row] = sqlite
        .query('SELECT id, device_token_id, device_name FROM cash_outs')
        .all()
      expect(row).toEqual({
        id: q.cashOutId,
        device_token_id: device.id,
        device_name: 'Studio Mac',
      })
    })

    it('refuses an expired quote, sending nothing', async () => {
      const q = await quoteSingle()
      sqlite.run(
        `UPDATE cash_out_quotes SET expires_at = '${new Date(Date.now() - 1000).toISOString()}'`,
      )
      const res = await serve(
        call('POST', '/predictions/u1~p1/cash-out', {
          body: {
            cashOutId: q.cashOutId,
            quoteId: q.quote!.quoteId,
            minProceeds: q.quote!.minProceeds,
          },
        }),
      )
      expect(res.status).toBe(409)
      expect((await errorOf(res)).code).toBe('quote_expired')
      expect(state.placed).toHaveLength(0)
    })

    it('refuses when the price fell under minProceeds, or ran far above it', async () => {
      const q = await quoteSingle()
      const body = {
        cashOutId: q.cashOutId,
        quoteId: q.quote!.quoteId,
        minProceeds: q.quote!.minProceeds,
      }
      state.market = { yes_bid_dollars: '0.5800' }
      const fell = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { body }),
      )
      expect(fell.status).toBe(409)
      expect((await errorOf(fell)).code).toBe('price_moved')
      // The web's own guard: a worst price more than 5¢ under the market's.
      state.market = { yes_bid_dollars: '0.6500' }
      const rose = await serve(
        call('POST', '/predictions/u1~p1/cash-out', { body }),
      )
      expect(rose.status).toBe(409)
      expect((await errorOf(rose)).code).toBe('price_moved')
      expect(state.placed).toHaveLength(0)
    })

    it('won’t quote more than held, or without a trade key', async () => {
      const over = await serve(
        call('POST', '/predictions/u1~p1/cash-out/quote', {
          body: { count: 121 },
        }),
      )
      expect(over.status).toBe(400)
      expect((await errorOf(over)).message).toMatch(/up to 120/)
      sqlite.run('DELETE FROM kalshi_trade_keys')
      const keyless = await serve(
        call('POST', '/predictions/u1~p1/cash-out/quote', { body: {} }),
      )
      expect(keyless.status).toBe(400)
      expect((await errorOf(keyless)).message).toMatch(/trade key/)
    })

    it('sells a Combo through its best maker quote, at no worse a price', async () => {
      const res = await serve(
        call('POST', '/predictions/u1~p2/cash-out/quote', { body: {} }),
      )
      const q = cashOutQuoteSchema.parse(await res.json())
      expect(q).toMatchObject({ kind: 'combo', count: 20, quote: null })

      state.quotes = [{ id: 'q2', yes_bid_dollars: '0.312', status: 'open' }]
      const live = cashOutViewSchema.parse(
        await (await serve(call('GET', `/cash-outs/${q.cashOutId}`))).json(),
      )
      expect(live).toMatchObject({
        status: 'quoting',
        quote: { id: 'q2', price: 0.312 },
      })

      const greedy = await serve(
        call('POST', '/predictions/u1~p2/cash-out', {
          body: { cashOutId: q.cashOutId, quoteId: 'q2', minProceeds: 6.5 },
        }),
      )
      expect(greedy.status).toBe(409)
      expect((await errorOf(greedy)).code).toBe('price_moved')
      expect(state.puts).toHaveLength(0)

      state.after = [
        { id: 'q2', status: 'executed', rfq_creator_order_id: 'ord-9' },
      ]
      state.fills = [
        {
          order_id: 'ord-9',
          count_fp: '20.00',
          yes_price_dollars: '0.3120',
          fee_cost: '0.31',
        },
      ]
      const sold = await serve(
        call('POST', '/predictions/u1~p2/cash-out', {
          body: {
            cashOutId: q.cashOutId,
            quoteId: 'q2',
            minProceeds: 20 * live.quote!.price,
          },
        }),
      )
      expect(sold.status).toBe(200)
      expect(cashOutViewSchema.parse(await sold.json())).toMatchObject({
        status: 'filled',
        filledCount: 20,
      })
      expect(state.puts).toHaveLength(1)
    })

    it('lets a Combo’s quotes run out after 5 minutes', async () => {
      const q = cashOutQuoteSchema.parse(
        await (
          await serve(
            call('POST', '/predictions/u1~p2/cash-out/quote', { body: {} }),
          )
        ).json(),
      )
      state.quotes = [{ id: 'q2', yes_bid_dollars: '0.312', status: 'open' }]
      sqlite.run(
        `UPDATE cash_outs SET created_at = '${new Date(Date.now() - 6 * 60_000).toISOString()}'`,
      )
      const res = await serve(
        call('POST', '/predictions/u1~p2/cash-out', {
          body: { cashOutId: q.cashOutId, quoteId: 'q2', minProceeds: 6.24 },
        }),
      )
      expect(res.status).toBe(409)
      expect((await errorOf(res)).code).toBe('quote_expired')
      expect(state.puts).toHaveLength(0)
      const [row] = sqlite.query('SELECT status FROM cash_outs').all()
      expect(row!.status).toBe('expired')
    })

    it('closes a Combo’s request when the app leaves', async () => {
      const q = cashOutQuoteSchema.parse(
        await (
          await serve(
            call('POST', '/predictions/u1~p2/cash-out/quote', { body: {} }),
          )
        ).json(),
      )
      const res = await serve(call('POST', `/cash-outs/${q.cashOutId}/cancel`))
      expect(cashOutViewSchema.parse(await res.json()).status).toBe('expired')
    })

    it('tells the web what a sale whose answer was lost did, and never sends it again', async () => {
      const fns = await provider('cashOut')
      const id = uuid()
      const sale = { predictionId: 'u1~p1', id, count: 10, limitCents: 59 }
      // Nothing under the id yet: nothing was sent.
      const none = await asWeb(fns.lookUpCashOut_createServerFn_handler, {
        id,
      })
      expect(none.error).toBeUndefined()
      expect(none.result).toBeNull()

      // It sold, but the answer never reached the browser.
      expect(
        (await asWeb(fns.cashOutSingle_createServerFn_handler, sale)).error,
      ).toBeUndefined()
      const found = await asWeb(fns.lookUpCashOut_createServerFn_handler, {
        id,
      })
      expect(cashOutViewSchema.parse(found.result)).toMatchObject({
        id,
        status: 'filled',
        filledCount: 10,
      })

      // Sent again with the same id: refused, and the record stands.
      const again = await asWeb(fns.cashOutSingle_createServerFn_handler, sale)
      expect(String((again.error as Error).message)).toMatch(/already sent/)
      expect(state.placed).toHaveLength(1)

      // One still in flight starts the Viewer's sync to look it up.
      sqlite.run(`UPDATE cash_outs SET status = 'unknown' WHERE id = '${id}'`)
      const syncs = state.syncs
      const checking = await asWeb(fns.lookUpCashOut_createServerFn_handler, {
        id,
      })
      expect(cashOutViewSchema.parse(checking.result).status).toBe('unknown')
      expect(state.syncs).toBe(syncs + 1)
    })

    it('sells the same as the web’s Cash out', async () => {
      const web = await asWeb(
        (await provider('cashOut')).cashOutSingle_createServerFn_handler,
        { predictionId: 'u1~p1', id: uuid(), count: 10, limitCents: 59 },
      )
      expect(web.error).toBeUndefined()
      const q = await quoteSingle(10)
      const native = cashOutViewSchema.parse(
        await (
          await serve(
            call('POST', '/predictions/u1~p1/cash-out', {
              body: {
                cashOutId: q.cashOutId,
                quoteId: q.quote!.quoteId,
                minProceeds: q.quote!.minProceeds,
              },
            }),
          )
        ).json(),
      )
      const { id: _w, ...webSale } = cashOutViewSchema.parse(web.result)
      const { id: _n, ...nativeSale } = native
      expect(nativeSale).toEqual(webSale)
      expect(state.placed.map((p) => p.o)).toEqual([
        state.placed[0]!.o,
        state.placed[0]!.o,
      ])
      const devices = sqlite
        .query('SELECT device_name FROM cash_outs ORDER BY created_at')
        .all()
        .map((r) => r.device_name)
      expect(devices.sort()).toEqual([null, 'Studio Mac'].sort())
    })
  })

  describe('trades', () => {
    beforeEach(() => allow({ trade: true }))

    it('approves an Agent’s proposal, as the Agents page does, recording the Mac', async () => {
      const now = Date.now()
      sqlite.run(
        `INSERT INTO trade_proposals (id,viewer_id,token_id,agent_name,market_ticker,market_title,side,action,count,limit_cents,max_cost_dollars,status,created_at,expires_at) VALUES ('tp1','u1','${agent.id}','Grok','${SINGLE}','Chiefs to win','yes','buy',10,60,6.5,'pending','${new Date(now).toISOString()}','${new Date(now + 600_000).toISOString()}'), ('tp2','u1','${agent.id}','Grok','${SINGLE}','Chiefs to win','yes','buy',10,60,6.5,'pending','${new Date(now).toISOString()}','${new Date(now + 600_000).toISOString()}')`,
      )
      const listed = tradingSchema.parse(
        await (await serve(call('GET', '/trades'))).json(),
      )
      expect(listed.trades.map((t) => t.status)).toEqual(['pending', 'pending'])

      const approved = tradeDecisionSchema.parse(
        await (await serve(call('POST', '/trades/tp1/approve'))).json(),
      )
      expect(approved).toMatchObject({
        status: 'filled',
        deviceName: 'Studio Mac',
        deviceTokenId: device.id,
      })
      expect(state.placed).toHaveLength(1)

      const rejected = tradeDecisionSchema.parse(
        await (await serve(call('POST', '/trades/tp2/reject'))).json(),
      )
      expect(rejected).toMatchObject({
        status: 'rejected',
        deviceName: 'Studio Mac',
      })
      // Not waiting any more: nothing to reject.
      expect(
        await (await serve(call('POST', '/trades/tp2/reject'))).json(),
      ).toBeNull()
    })
  })

  describe('roster moves', () => {
    beforeEach(() => allow({ roster: true }))

    const move = (moveId = uuid()) => ({
      moveId,
      kind: 'add' as const,
      add: { espnId: 11, name: 'Keegan Murray' },
      dropId: 22,
      bid: null,
    })

    it('offers the move sheet, then makes a move once, recording the Mac', async () => {
      const options = moveOptionsSchema.parse(
        await (await serve(call('GET', `/fantasy/${LEAGUE_ID}/moves`))).json(),
      )
      expect(options).toMatchObject({ enabled: true, budget: null, moves: [] })

      const key = uuid()
      const body = move()
      const res = await serve(
        call('POST', `/fantasy/${LEAGUE_ID}/moves`, { key, body }),
      )
      expect(res.status).toBe(200)
      expect(fantasyMoveSchema.parse(await res.json())).toMatchObject({
        id: body.moveId,
        status: 'done',
        drop: { espnId: 22, name: 'Jordan Clarkson' },
      })
      await serve(call('POST', `/fantasy/${LEAGUE_ID}/moves`, { key, body }))
      // A fresh key with the same move id: the move's own guard.
      await serve(call('POST', `/fantasy/${LEAGUE_ID}/moves`, { body }))
      expect(state.espnPosts).toHaveLength(1)
      const [row] = sqlite
        .query('SELECT device_token_id, device_name FROM fantasy_moves')
        .all()
      expect(row).toEqual({
        device_token_id: device.id,
        device_name: 'Studio Mac',
      })
    })

    it('hands the key back when the move couldn’t be recorded, then makes it once', async () => {
      const key = uuid()
      const body = move()
      writeFailsOnce(fantasyMoves)
      const failed = await serve(
        call('POST', `/fantasy/${LEAGUE_ID}/moves`, { key, body }),
      )
      expect(failed.status).toBe(500)
      expect(state.espnPosts).toHaveLength(0)
      const retry = await serve(
        call('POST', `/fantasy/${LEAGUE_ID}/moves`, { key, body }),
      )
      expect(retry.status).toBe(200)
      expect(retry.headers.get('idempotent-replayed')).toBeNull()
      expect(fantasyMoveSchema.parse(await retry.json())).toMatchObject({
        id: body.moveId,
        status: 'done',
      })
      expect(state.espnPosts).toHaveLength(1)
    })

    it('says why a move can’t be made, as the web does', async () => {
      const bad = await serve(
        call('POST', `/fantasy/${LEAGUE_ID}/moves`, {
          body: { ...move(), add: { espnId: 33, name: 'Taken' } },
        }),
      )
      expect(bad.status).toBe(400)
      const missing = await serve(
        call('POST', '/fantasy/u2~basketball~7/moves', { body: move() }),
      )
      expect(missing.status).toBe(404)
      const invalid = await serve(
        call('POST', `/fantasy/${LEAGUE_ID}/moves`, {
          body: { ...move(), moveId: 'nope' },
        }),
      )
      expect(invalid.status).toBe(400)
      expect((await errorOf(invalid)).message).toMatch(/^moveId: /)
      expect(state.espnPosts).toHaveLength(0)

      // A move id from another league: refused, not that league's move.
      sqlite.run(
        "INSERT INTO fantasy_leagues (id,viewer_id,sport,league_id,season,team_id,name,updated_at) VALUES ('u1~basketball~8','u1','basketball','8',2027,3,'Home','x')",
      )
      const body = move()
      expect(
        (await serve(call('POST', `/fantasy/${LEAGUE_ID}/moves`, { body })))
          .status,
      ).toBe(200)
      const elsewhere = await serve(
        call('POST', '/fantasy/u1~basketball~8/moves', { body }),
      )
      expect(elsewhere.status).toBe(422)
      expect((await errorOf(elsewhere)).code).toBe('idempotency_mismatch')
      expect(state.espnPosts).toHaveLength(1)
    })

    it('answers 409 landing_changed with the new day, and no day is no check', async () => {
      const post = (body: unknown) =>
        serve(call('POST', `/fantasy/${LEAGUE_ID}/moves`, { body }))
      const body = move()
      const changed = await post({ ...body, landsOn: 1 })
      expect(changed.status).toBe(409)
      expect(apiErrorSchema.parse(await changed.json()).error).toMatchObject({
        code: 'landing_changed',
        landsOn: { date: null, isNow: true },
      })
      expect(state.espnPosts).toHaveLength(0)
      expect((await post(body)).status).toBe(200)
    })

    it('makes the same move as the web’s league page', async () => {
      const web = await asWeb(
        (await provider('fantasy')).makeMove_createServerFn_handler,
        { leagueId: LEAGUE_ID, ...move() },
      )
      expect(web.error).toBeUndefined()
      state.league = structuredClone(LEAGUE)
      const native = fantasyMoveSchema.parse(
        await (
          await serve(
            call('POST', `/fantasy/${LEAGUE_ID}/moves`, {
              body: { ...move(), dropId: 23 },
            }),
          )
        ).json(),
      )
      const strip = ({
        id: _i,
        createdAt: _c,
        updatedAt: _u,
        drop: _d,
        ...m
      }: ReturnType<typeof fantasyMoveSchema.parse>) => m
      expect(strip(native)).toEqual(strip(fantasyMoveSchema.parse(web.result)))
      expect(state.espnPosts).toHaveLength(2)
    })
  })

  describe('the lineup', () => {
    const at = `/fantasy/${LEAGUE_ID}/lineup`
    const lineup = async () =>
      fantasyLineupSchema.parse(await (await serve(call('GET', at))).json())
    const change = async (espnId = 23, over = {}) => ({
      changeId: uuid(),
      period: 40,
      revision: (await lineup()).revision,
      landsOn: 40,
      moves: [{ espnId, toSlotId: 11 }],
      ...over,
    })
    const post = (body: unknown, key = uuid()) =>
      serve(call('POST', at, { body, key }))

    it('reads with `read`, and only the Viewer’s own ESPN league', async () => {
      const l = await lineup()
      expect(l.rows.map((r) => r.player?.espnId ?? null)).toEqual([
        22,
        null,
        23,
        24,
      ])
      // The schedule can't be read here: said, not shown as a day off.
      expect(l.rows[0].player?.games).toBeNull()
      expect((await serve(call('GET', `${at}?period=x`))).status).toBe(400)
      expect(
        (await serve(call('GET', '/fantasy/u2~basketball~7/lineup'))).status,
      ).toBe(404)
      expect((await serve(call('GET', at, { token: null }))).status).toBe(401)
    })

    it('needs `roster` to change it, or to follow a change', async () => {
      const body = await change()
      const refused = await post(body)
      expect(refused.status).toBe(403)
      expect(await errorOf(refused)).toMatchObject({ code: 'missing_scope' })
      expect(
        (await serve(call('GET', `${at}/changes/${body.changeId}`))).status,
      ).toBe(403)
      expect(state.espnPosts).toEqual([])
    })

    it('sends a change once, replays it, and says how it stands', async () => {
      await allow({ roster: true })
      const body = await change()
      const key = uuid()
      const first = lineupChangeSchema.parse(
        await (await post(body, key)).json(),
      )
      expect(first).toMatchObject({ status: 'done', id: body.changeId })
      // The same request, and the same change under a new key.
      expect(await (await post(body, key)).json()).toEqual(first)
      expect((await post(body)).status).toBe(200)
      expect(state.espnPosts).toHaveLength(1)
      const read = await serve(call('GET', `${at}/changes/${body.changeId}`))
      expect(lineupChangeSchema.parse(await read.json()).status).toBe('done')
      expect((await serve(call('GET', `${at}/changes/${uuid()}`))).status).toBe(
        404,
      )
    })

    it('answers why it wasn’t sent', async () => {
      await allow({ roster: true })
      const code = async (body: unknown) => {
        const res = await post(body)
        return [res.status, (await errorOf(res)).code]
      }
      expect(await code(await change(24))).toEqual([409, 'player_locked'])
      expect(await code(await change(23, { revision: 'old' }))).toEqual([
        409,
        'lineup_changed',
      ])
      expect(await code(await change(23, { landsOn: 41 }))).toEqual([
        409,
        'landing_changed',
      ])
      expect(
        await code(await change(23, { moves: [{ espnId: 23, toSlotId: 4 }] })),
      ).toEqual([400, 'bad_request'])
      expect(state.espnPosts).toEqual([])
    })
  })

  describe('available players', () => {
    const players = (query = '', token: string | null = device.token) =>
      serve(call('GET', `/fantasy/${LEAGUE_ID}/players${query}`, { token }))

    it('reads with `read` alone, from any credential, never someone else’s league', async () => {
      const mine = await players()
      expect(mine.status).toBe(200)
      expect((await players('', agent.token)).status).toBe(200)
      expect(
        (
          await serve(
            call('GET', `/fantasy/${LEAGUE_ID}/players`, {
              token: null,
              headers: cookie,
            }),
          )
        ).status,
      ).toBe(200)
      expect((await players('', null)).status).toBe(401)
      expect(
        (await serve(call('GET', '/fantasy/u2~basketball~7/players'))).status,
      ).toBe(404)
      expect(
        (await serve(call('POST', `/fantasy/${LEAGUE_ID}/players`))).status,
      ).toBe(405)
    })

    it('lists them as the web’s Players tab does', async () => {
      const view = fantasyPlayersSchema.parse(await (await players()).json())
      expect(view).toMatchObject({
        provider: 'espn',
        sport: 'basketball',
        order: 'owned',
        found: 3,
        position: null,
        more: false,
        positions: [
          { label: 'PG', ids: [1] },
          { label: 'SF', ids: [3] },
        ],
      })
      const [table] = view.tables
      expect(table!.columns.map((c) => c.key)).toEqual([
        'fpts',
        'avg',
        'owned',
        'change',
      ])
      expect(table!.players.map((p) => [p.name, p.waivers])).toEqual([
        ['Waiver Guard', true],
        ['Keegan Murray', false],
        ['Deep Bench', false],
      ])
      expect(table!.players[1]!.cells).toEqual({
        fpts: '410.0',
        avg: '27.3',
        owned: '44.4',
        change: '+5.5',
      })

      // The same as the web's server function, browsed by the shared view.
      const web = await asWeb(
        (await provider('fantasy')).getAvailablePlayers_createServerFn_handler,
        { leagueId: LEAGUE_ID },
      )
      expect(web.error).toBeUndefined()
      const { availableView, availableViewInput } =
        await import('@/lib/fantasy/availableView')
      expect(view).toEqual(
        availableView(
          'basketball',
          'espn',
          web.result as never,
          availableViewInput.parse({}),
        ),
      )
    })

    it('has rostered Players only when asked, with whose they are', async () => {
      const read = async (query: string) =>
        fantasyPlayersSchema.parse(await (await players(query)).json())
      const some = await read('?q=taken')
      expect([some.who, some.found]).toEqual(['available', 0])
      const all = await read('?who=all&q=taken')
      expect(all).toMatchObject({
        who: 'all',
        found: 1,
        rosteredMissing: false,
      })
      expect(all.tables[0]!.players[0]).toMatchObject({
        name: 'Taken',
        waivers: false,
        rosteredBy: { teamId: 4, team: null, mine: false },
      })
      const free = (await read('?who=all&q=keeg')).tables[0]!.players[0]!
      expect(free.rosteredBy).toBeUndefined()
      expect((await players('?who=mine')).status).toBe(400)
    })

    it('searches, filters by position, sorts and pages', async () => {
      const names = async (query: string) => {
        const v = fantasyPlayersSchema.parse(
          await (await players(query)).json(),
        )
        return {
          v,
          names: v.tables.flatMap((t) => t.players.map((p) => p.name)),
        }
      }
      expect((await names('?q=keeg')).names).toEqual(['Keegan Murray'])
      const pg = await names('?position=PG')
      expect(pg.names).toEqual(['Waiver Guard', 'Deep Bench'])
      expect(pg.v.position).toBe('PG')
      const sorted = await names('?sort=fpts')
      expect(sorted.names).toEqual([
        'Keegan Murray',
        'Waiver Guard',
        'Deep Bench',
      ])
      expect(sorted.v.tables[0]!.sort).toBe('fpts')
      expect((await names('?sort=owned&flipped=1')).names).toEqual([
        'Deep Bench',
        'Keegan Murray',
        'Waiver Guard',
      ])
      const first = await names('?limit=2')
      expect(first.names).toHaveLength(2)
      expect(first.v.more).toBe(true)
      const next = await names('?limit=2&offset=2')
      expect(next.names).toEqual(['Deep Bench'])
      expect(next.v.more).toBe(false)
      expect((await players('?limit=0')).status).toBe(400)
      expect((await players('?span=lately')).status).toBe(400)
    })

    it('feeds a roster add: add, add with a drop, and a claim', async () => {
      await allow({ roster: true })
      const view = fantasyPlayersSchema.parse(await (await players()).json())
      const pick = (name: string) =>
        view.tables[0]!.players.find((p) => p.name === name)!
      const add = async (p: ReturnType<typeof pick>, dropId: number | null) => {
        const res = await serve(
          call('POST', `/fantasy/${LEAGUE_ID}/moves`, {
            body: {
              moveId: uuid(),
              kind: p.waivers ? 'claim' : 'add',
              add: { espnId: p.espnId, name: p.name },
              dropId,
              bid: null,
            },
          }),
        )
        expect(res.status).toBe(200)
        return fantasyMoveSchema.parse(await res.json())
      }
      expect(await add(pick('Keegan Murray'), null)).toMatchObject({
        kind: 'add',
        add: { espnId: 11 },
        drop: null,
        status: 'done',
      })
      expect(await add(pick('Deep Bench'), 23)).toMatchObject({
        kind: 'add',
        drop: { espnId: 23, name: 'Bench Guy' },
      })
      expect(await add(pick('Waiver Guard'), 22)).toMatchObject({
        kind: 'claim',
        add: { espnId: 12 },
      })
      const items = (
        state.espnPosts as Array<{
          type: string
          items: Array<{ type: string; playerId: number }>
        }>
      ).map((m) => [m.type, m.items.map((i) => `${i.type}:${i.playerId}`)])
      expect(items).toEqual([
        ['FREEAGENT', ['ADD:11']],
        ['FREEAGENT', ['ADD:14', 'DROP:23']],
        ['WAIVER', ['ADD:12', 'DROP:22']],
      ])
    })
  })

  describe('account', () => {
    it('sets the price display as the web does, for every client', async () => {
      const viewer = await provider('viewer')
      const stored = () =>
        sqlite.query('SELECT price_display FROM viewer_settings').all()

      const web = await asWeb(viewer.setPriceDisplay_createServerFn_handler, {
        display: 'multiplier',
      })
      expect(web.result).toBe('multiplier')
      expect(stored()).toEqual([{ price_display: 'multiplier' }])

      const key = uuid()
      const send = () =>
        serve(
          call('POST', '/price-display', {
            body: { priceDisplay: 'cents' },
            key,
          }),
        )
      const native = await send()
      expect(native.status).toBe(200)
      expect(priceDisplaySchema.parse(await native.json())).toEqual({
        priceDisplay: 'cents',
      })
      expect(stored()).toEqual([{ price_display: 'cents' }])
      const viewerView = (await (
        await serve(call('GET', '/viewer'))
      ).json()) as { priceDisplay: string }
      expect(viewerView.priceDisplay).toBe('cents')

      // A retry with the same key gets the same answer, and runs nothing.
      const retry = await send()
      expect(retry.headers.get('idempotent-replayed')).toBe('true')
      expect(await retry.json()).toEqual({ priceDisplay: 'cents' })

      const bad = await serve(
        call('POST', '/price-display', { body: { priceDisplay: 'decimal' } }),
      )
      expect(bad.status).toBe(400)
      expect(stored()).toEqual([{ price_display: 'cents' }])
    })

    it('follows, reacts, marks read and orders Leagues as the web does', async () => {
      const viewer = await provider('viewer')
      const follow = { kind: 'league', target: 'nhl', following: true }
      const web = await asWeb(viewer.setFollow_createServerFn_handler, follow)
      const native = await serve(call('POST', '/follows', { body: follow }))
      expect(followsSchema.parse(await native.json())).toEqual(web.result)

      const college = await serve(
        call('POST', '/follows', {
          body: { kind: 'league', target: 'cfb', following: true },
        }),
      )
      expect(college.status).toBe(400)
      expect((await errorOf(college)).message).toMatch(/^College/)

      const order = { order: ['nhl', 'nfl', 'bogus'], hidden: ['mlb'] }
      const webOrder = await asWeb(
        viewer.setLeagueSettings_createServerFn_handler,
        order,
      )
      const nativeOrder = leagueSettingsSchema.parse(
        await (
          await serve(call('POST', '/league-order', { body: order }))
        ).json(),
      )
      expect(nativeOrder).toEqual(webOrder.result)
      expect(nativeOrder.hidden).toEqual(['mlb'])
      expect(nativeOrder.order).not.toContain('bogus')

      const react = await serve(
        call('POST', '/reactions', { body: { itemId: 'it_1', emoji: '🔥' } }),
      )
      expect(react.status).toBe(204)
      expect(sqlite.query('SELECT emoji FROM reactions').all()).toEqual([
        { emoji: '🔥' },
      ])
      const clear = await serve(
        call('POST', '/reactions', { body: { itemId: 'it_1', emoji: null } }),
      )
      expect(clear.status).toBe(204)
      expect(sqlite.query('SELECT * FROM reactions').all()).toHaveLength(0)
      const nope = await serve(
        call('POST', '/reactions', { body: { itemId: 'it_x', emoji: '🔥' } }),
      )
      expect(nope.status).toBe(404)

      const read = await serve(
        call('POST', '/read-marker', {
          body: { readAt: '2026-10-17T18:00:00Z' },
        }),
      )
      expect(read.status).toBe(204)
      expect(sqlite.query('SELECT read_at FROM read_markers').all()).toEqual([
        { read_at: '2026-10-17T18:00:00Z' },
      ])
      // Never back.
      await serve(
        call('POST', '/read-marker', {
          body: { readAt: '2026-10-17T17:00:00Z' },
        }),
      )
      expect(sqlite.query('SELECT read_at FROM read_markers').all()).toEqual([
        { read_at: '2026-10-17T18:00:00Z' },
      ])
    })

    it('refuses a body that isn’t JSON, or a GET', async () => {
      const res = await serveApiV1(
        new Request(`${BASE}/api/v1/follows`, {
          method: 'POST',
          headers: {
            authorization: `Bearer ${device.token}`,
            'idempotency-key': uuid(),
          },
          body: '{nope',
        }),
        env,
      )
      expect(res.status).toBe(400)
      const asGet = await serve(call('GET', '/follows'))
      expect(asGet.status).toBe(405)
      expect(asGet.headers.get('allow')).toBe('POST')
    })
  })
})
