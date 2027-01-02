/**
 * /api/v1's extras end to end, in process: the real migrations on Bun's
 * in-memory SQLite, real tokens, Requests. Sharp picks, a Prediction's
 * odds, the Record for a range, a Fantasy league's race and other reads,
 * and Who Has?. Each answer is checked against its published schema and
 * against the web app's server function for the same thing. Nothing
 * leaves the process: the reads that would ask ESPN or Sleeper are only
 * asked here where they answer before that (a league that isn't the
 * Viewer's, a Matchup that isn't in the league). Bun only.
 */

import { beforeAll, describe, expect, it, vi } from 'vitest'
import { runWithStartContext } from '@tanstack/start-storage-context'
import { asWritten } from '../../helpers/asWritten'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { CloudflareEnv } from '@/lib/db'
import type * as Db from '@/lib/db'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import type { Allowance, RateWindow } from '@/lib/agents/rateLimit'
import type { MatchupView } from '@/lib/fantasy/matchup'
import type { RecordEntry } from '@/lib/kalshi/record'
import { hitAllowance } from '@/lib/agents/rateLimit'
import { apiErrorSchema, predictionRecordSchema } from '@/lib/api/schemas'
import {
  leagueActivitySchema,
  matchupRaceSchema,
  matchupScheduleSchema,
  predictionDetailSchema,
  recordSummarySchema,
  sharpHistorySchema,
  sharpSlateSchema,
  whatIfSchema,
  whoHasAnswerSchema,
  whoHasSchema,
} from '@/lib/api/schemasExtras'
import { buildRecord, calibrationOf } from '@/lib/kalshi/record'
import { recordRange } from '@/lib/kalshi/recordRange'
import { sportsDayOf } from '@/lib/model/sportsDay'

type AppDb = Awaited<ReturnType<typeof sqliteDb>>['db']
type ServerFn = (opts: { data?: unknown }) => Promise<{
  result?: unknown
  error?: unknown
}>

const state = vi.hoisted(() => ({ db: null as unknown, env: null as unknown }))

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
// Nothing here may ask a provider: a test that did would fail loudly.
const noNetwork = () => Promise.reject(new Error('no network in tests'))
vi.stubGlobal('fetch', noNetwork)

const BASE = 'https://sportsline.dev'
const TODAY = sportsDayOf(new Date())
const rates = new Map<string, Map<string, RateWindow>>()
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
} as unknown as CloudflareEnv
state.env = env

const cookie = { cookie: 'session=good' }
let token = ''
let deviceToken = ''
let readOnlyDevice = ''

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

// The Start compiler's provider split of each server function module.
const providers = {
  sharp: () =>
    // @ts-expect-error The provider split is a query, not a TS path.
    import('@/lib/sharp/server?tss-serverfn-split'),
  kalshi: () =>
    // @ts-expect-error The provider split is a query, not a TS path.
    import('@/lib/kalshi/predictionDetail?tss-serverfn-split'),
  fantasy: () =>
    // @ts-expect-error The provider split is a query, not a TS path.
    import('@/lib/fantasy/server?tss-serverfn-split'),
}
async function provider(
  name: keyof typeof providers,
): Promise<Record<string, ServerFn>> {
  return (await providers[name]()) as Record<string, ServerFn>
}

const bearer = (t = token) => ({ authorization: `Bearer ${t}` })

describe.skipIf(!isBun)('/api/v1 extras', () => {
  let serveApiV1: typeof ServeApiV1

  const call = (path: string, headers: Record<string, string> = bearer()) =>
    serveApiV1(new Request(`${BASE}/api/v1${path}`, { headers }), env)
  const read = async (path: string, headers?: Record<string, string>) => {
    const res = await call(path, headers)
    expect(res.status, path).toBe(200)
    return (await res.json()) as unknown
  }
  const refusal = async (path: string, headers?: Record<string, string>) => {
    const res = await call(path, headers)
    return {
      status: res.status,
      ...apiErrorSchema.parse(await res.json()).error,
    }
  }
  const post = (
    path: string,
    body: unknown,
    t = deviceToken,
    key = crypto.randomUUID(),
  ) =>
    serveApiV1(
      new Request(`${BASE}/api/v1${path}`, {
        method: 'POST',
        headers: {
          ...bearer(t),
          'content-type': 'application/json',
          'idempotency-key': key,
        },
        body: JSON.stringify(body),
      }),
      env,
    )

  beforeAll(async () => {
    const { sqlite, db } = await sqliteDb()
    state.db = db
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','Viewer','v@example.com',1,0,0),('u2','Other','o@example.com',1,0,0)",
    )
    const { createToken } = await import('@/lib/agents/tokens')
    token = (await createToken(db as never, 'u1', 'Grok')).token
    deviceToken = (
      await createToken(
        db as never,
        'u1',
        'Studio Mac',
        ['read'],
        new Date(),
        'device',
      )
    ).token
    const readOnly = await createToken(
      db as never,
      'u1',
      'Read-only Mac',
      ['read'],
      new Date(),
      'device',
    )
    readOnlyDevice = readOnly.token
    const { apiTokens } = await import('@/lib/db/schema')
    const { eq } = await import('drizzle-orm')
    await (db as AppDb)
      .update(apiTokens)
      .set({ scopes: ['read'] })
      .where(eq(apiTokens.id, readOnly.id))
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
  })

  describe('Sharp picks', () => {
    it('answers no slate before the first', async () => {
      expect(sharpSlateSchema.parse(await read('/sharp'))).toBeNull()
      expect(sharpHistorySchema.parse(await read('/sharp/history'))).toEqual([])
    })

    it('serves the slate and the history as the web does', async () => {
      const { sharpPicks } = await import('@/lib/db/schema')
      const pick = {
        kind: 'single' as const,
        league: 'nba' as const,
        gameId: null,
        startsAt: `${TODAY}T23:00:00Z`,
        marketTicker: 'KXNBAGAME-X-BOS',
        side: 'yes' as const,
        marketKind: 'moneyline' as const,
        title: 'Celtics win',
        gameLabel: 'NYK @ BOS',
        gameTitle: 'New York vs Boston',
        fair: 0.6,
        price: 0.55,
        fee: 0.01,
        edge: 0.04,
        evPerDollar: 0.07,
        grade: 'strong' as const,
        sources: [{ source: 'pinnacle', prob: 0.6 }],
        legs: null,
        form: { lean: 1.5, note: 'BOS 5-1 last 7 days' },
        worthItUnder: null,
        currentPrice: null,
        currentEdge: null,
        checkedAt: null,
        closingPrice: null,
        result: null,
        createdAt: `${TODAY}T15:00:00Z`,
      }
      await (state.db as AppDb).insert(sharpPicks).values([
        {
          ...pick,
          id: '2026-01-01:1',
          day: '2026-01-01',
          rank: 1,
          result: 'won',
          closingPrice: 0.6,
        },
        { ...pick, id: `${TODAY}:2`, day: TODAY, rank: 2, grade: 'edge' },
        {
          ...pick,
          id: `${TODAY}:1`,
          day: TODAY,
          rank: 1,
          kind: 'combo',
          marketTicker: null,
          side: null,
          marketKind: null,
          form: null,
          worthItUnder: 0.3,
          legs: [
            {
              marketTicker: 'KXNBAGAME-X-BOS',
              side: 'yes',
              title: 'Celtics win',
              gameLabel: 'NYK @ BOS',
              league: 'nba',
              startsAt: `${TODAY}T23:00:00Z`,
              fair: 0.6,
              price: 0.55,
              currentPrice: null,
              closingPrice: null,
              result: null,
            },
          ],
        },
      ])
      const sharp = await provider('sharp')

      const slate = sharpSlateSchema.parse(await read('/sharp'))
      expect(slate?.day).toBe(TODAY)
      expect(slate?.picks.map((p) => p.id)).toEqual([
        `${TODAY}:1`,
        `${TODAY}:2`,
      ])
      expect(slate).toEqual(
        (await asWeb(sharp.getSharpSlate_createServerFn_handler)).result,
      )

      const history = sharpHistorySchema.parse(await read('/sharp/history'))
      expect(history.map((p) => p.id)).toEqual([
        `${TODAY}:1`,
        `${TODAY}:2`,
        '2026-01-01:1',
      ])
      expect(history).toEqual(
        (await asWeb(sharp.getSharpHistory_createServerFn_handler)).result,
      )
    })
  })

  describe('Predictions', () => {
    const now = Date.now()
    const iso = (msAgo: number) => new Date(now - msAgo).toISOString()
    const HOUR = 3_600_000

    beforeAll(async () => {
      const db = state.db as AppDb
      const { kalshiAccounts, kalshiPrices, predictions } =
        await import('@/lib/db/schema')
      await db.insert(kalshiAccounts).values({
        viewerId: 'u1',
        keyId: 'key-0001',
        keyType: 'rsa',
        keyCiphertext: 'x',
        keyIv: 'x',
        scopes: ['read'],
        status: 'ok',
        lastError: null,
        connectedAt: iso(90 * 24 * HOUR),
        syncedAt: iso(HOUR),
      } as never)
      const base = {
        viewerId: 'u1',
        kind: 'single',
        side: 'no',
        contracts: 10,
        cost: 4,
        updatedAt: iso(0),
      }
      await db.insert(predictions).values([
        {
          ...base,
          id: 'u1~pr_open',
          marketTicker: 'KXNBAGAME-OPEN',
          title: 'Knicks to lose',
          status: 'open',
          openedAt: iso(48 * HOUR),
        },
        {
          ...base,
          id: 'u1~pr_won',
          marketTicker: 'KXNFLGAME-WON',
          title: 'Bills to win',
          side: 'yes',
          status: 'settled',
          result: 'won',
          pnl: 6,
          openedAt: iso(3 * 24 * HOUR),
          settledAt: iso(2 * 24 * HOUR),
        },
        {
          ...base,
          id: 'u1~pr_old',
          marketTicker: 'KXNHLGAME-OLD',
          title: 'Bruins to win',
          side: 'yes',
          status: 'settled',
          result: 'lost',
          pnl: -4,
          openedAt: iso(20 * 24 * HOUR),
          settledAt: iso(19 * 24 * HOUR),
        },
      ] as never)
      const minute = (msAgo: number) => iso(msAgo).slice(0, 16)
      await db.insert(kalshiPrices).values([
        { ticker: 'KXNBAGAME-OPEN', at: minute(47 * HOUR), chance: 0.4 },
        { ticker: 'KXNBAGAME-OPEN', at: minute(30 * HOUR), chance: 0.45 },
        { ticker: 'KXNBAGAME-OPEN', at: minute(2 * HOUR), chance: 0.3 },
      ])
    })

    it('reads a Prediction’s odds over its life as the web’s sheet does', async () => {
      const detail = predictionDetailSchema.parse(
        await read('/predictions/u1~pr_open'),
      )
      // The Viewer holds NO: their side's chance.
      expect(detail.history.map((h) => h.chance)).toEqual([0.6, 0.55, 0.7])
      expect(detail.entryChance).toBe(0.4)
      const kalshi = await provider('kalshi')
      const web = await asWeb(
        kalshi.getPredictionDetail_createServerFn_handler,
        {
          id: 'u1~pr_open',
        },
      )
      expect(detail).toEqual(web.result)
      expect(await read('/predictions/u1~pr_open?window=life')).toEqual(
        web.result,
      )
    })

    it('reads its last day with window=day', async () => {
      const day = predictionDetailSchema.parse(
        await read('/predictions/u1~pr_open?window=day'),
      )
      expect(day.history.map((h) => h.chance)).toEqual([0.7])
      // A settled one ends at its result, inside the window too.
      const won = predictionDetailSchema.parse(
        await read('/predictions/u1~pr_won?window=day'),
      )
      expect(won.history.at(-1)?.chance).toBe(1)
    })

    it('refuses another’s, an unknown one and a bad window', async () => {
      expect(await refusal('/predictions/u1~pr_nope')).toMatchObject({
        status: 404,
        code: 'not_found',
      })
      expect(
        await refusal('/predictions/u1~pr_open?window=week'),
      ).toMatchObject({
        status: 400,
        code: 'bad_request',
      })
      // /predictions/record is still the Record's entries, not a Prediction.
      expect(
        predictionRecordSchema.parse(await read('/predictions/record')).record,
      ).toHaveLength(3)
    })

    it('builds the Record for a range as the web does on the device', async () => {
      const { record: entries } = predictionRecordSchema.parse(
        await read('/predictions/record'),
      )
      const week = recordSummarySchema.parse(
        await read('/predictions/record/summary?tz=America/New_York'),
      )
      expect(week.linked).toBe(true)
      expect(week.range.key).toBe('7d')
      expect(week.range.to).toBeNull()
      const range = {
        from: new Date(week.range.from!),
        to: null,
      }
      expect(week.record).toEqual(
        JSON.parse(
          JSON.stringify(
            buildRecord(
              entries as Array<RecordEntry>,
              range,
              'America/New_York',
            ),
          ),
        ),
      )
      expect(week.calibration).toEqual(
        calibrationOf(entries as Array<RecordEntry>, range),
      )
      // The open one and the won one, made within the week.
      expect(week.record.totals.count).toBe(2)

      const all = recordSummarySchema.parse(
        await read('/predictions/record/summary?range=all'),
      )
      expect(all.timeZone).toBe('UTC')
      expect(all.range).toEqual({ key: 'all', from: null, to: null })
      expect(all.record.totals.count).toBe(3)
      expect(all.record.totals.won).toBe(1)
      expect(all.record.totals.lost).toBe(1)
      expect(all.calibration.count).toBe(2)
    })

    it('counts a custom range of the Viewer’s own days', async () => {
      const day = (msAgo: number) =>
        new Date(now - msAgo).toISOString().slice(0, 10)
      const from = day(25 * 24 * HOUR)
      const to = day(10 * 24 * HOUR)
      const custom = recordSummarySchema.parse(
        await read(
          `/predictions/record/summary?range=custom&from=${from}&to=${to}&tz=UTC`,
        ),
      )
      const range = recordRange('custom', { from, to }, 'UTC')
      expect(custom.range).toEqual({
        key: 'custom',
        from: range.from!.toISOString(),
        to: range.to!.toISOString(),
      })
      expect(custom.record.totals.count).toBe(1)
      expect(custom.record.totals.lost).toBe(1)
    })

    it('refuses a bad range, day or zone', async () => {
      for (const query of [
        'range=year',
        'range=custom&from=2026-02-30',
        'range=custom&from=2026-03-02&to=2026-03-01',
        'tz=Mars/Olympus',
      ]) {
        expect(
          await refusal(`/predictions/record/summary?${query}`),
          query,
        ).toMatchObject({ status: 400, code: 'bad_request' })
      }
    })
  })

  describe('Fantasy extras', () => {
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
        lineup: [],
      },
      opponent: null,
      others: [
        {
          left: {
            teamId: 3,
            name: 'C',
            abbrev: 'C',
            logo: null,
            record: null,
            score: 70,
          },
          right: null,
        },
      ],
    }

    beforeAll(async () => {
      const db = state.db as AppDb
      const { fantasyLeagues, fantasyScorePoints } =
        await import('@/lib/db/schema')
      const league = {
        sport: 'football',
        leagueId: '123',
        season: 2026,
        name: 'Office League',
        updatedAt: `${TODAY}T12:00:00Z`,
      }
      await db.insert(fantasyLeagues).values([
        {
          ...league,
          id: 'u1~fl_1',
          viewerId: 'u1',
          teamId: 1,
          matchup: MATCHUP,
        },
        {
          ...league,
          id: 'u1~fl_hoops',
          viewerId: 'u1',
          sport: 'basketball',
          leagueId: '9',
        },
        { ...league, id: 'u2~fl_other', viewerId: 'u2', leagueId: '456' },
      ] as never)
      await db.insert(fantasyScorePoints).values([
        {
          leagueRowId: 'u1~fl_1',
          at: `${TODAY}T18:10:00Z`,
          matchupPeriod: 7,
          mine: 20,
          opponent: 12,
        },
        {
          leagueRowId: 'u1~fl_1',
          at: `${TODAY}T18:00:00Z`,
          matchupPeriod: 7,
          mine: 10,
          opponent: 12,
        },
        // Last week's: not this period's race.
        {
          leagueRowId: 'u1~fl_1',
          at: '2026-01-01T18:00:00Z',
          matchupPeriod: 6,
          mine: 99,
          opponent: 1,
        },
      ])
    })

    it('reads the race as the web does', async () => {
      const race = matchupRaceSchema.parse(await read('/fantasy/u1~fl_1/race'))
      expect(race).toEqual([
        { at: `${TODAY}T18:00:00Z`, mine: 10, opponent: 12 },
        { at: `${TODAY}T18:10:00Z`, mine: 20, opponent: 12 },
      ])
      const fantasy = await provider('fantasy')
      expect(
        (
          await asWeb(fantasy.getMatchupRace_createServerFn_handler, {
            leagueId: 'u1~fl_1',
          })
        ).result,
      ).toEqual(race)
      // No Matchup stored yet: no race.
      expect(await read('/fantasy/u1~fl_hoops/race')).toEqual([])
    })

    it('answers What-if only for a football points league', async () => {
      expect(
        whatIfSchema.parse(await read('/fantasy/u1~fl_hoops/what-if')),
      ).toBeNull()
      const fantasy = await provider('fantasy')
      expect(
        (
          await asWeb(fantasy.getWhatIf_createServerFn_handler, {
            leagueId: 'u1~fl_hoops',
          })
        ).result,
      ).toBeNull()
    })

    it('says when another Matchup isn’t in the league this week', async () => {
      expect(await refusal('/fantasy/u1~fl_1/matchups/99')).toMatchObject({
        status: 404,
        message: 'No such Matchup this week',
      })
      expect(await refusal('/fantasy/u1~fl_1/matchups/x')).toMatchObject({
        status: 400,
      })
    })

    it('refuses another Viewer’s league everywhere, without asking a provider', async () => {
      for (const path of [
        '/fantasy/u2~fl_other/race',
        '/fantasy/u2~fl_other/day?scoringPeriod=3',
        '/fantasy/u2~fl_other/schedule',
        '/fantasy/u2~fl_other/matchups/3',
        '/fantasy/u2~fl_other/activity',
        '/fantasy/u2~fl_other/what-if',
        '/fantasy/u2~fl_other/history',
        `/fantasy/${'x'.repeat(301)}/race`,
      ]) {
        expect(await refusal(path), path).toMatchObject({
          status: path.includes('xxx') ? 400 : 404,
        })
      }
    })

    it('has the Games of the Matchup’s days, those to come too', async () => {
      const refused = await refusal('/fantasy/u1~fl_1/schedule')
      expect(refused).toMatchObject({
        status: 400,
        message: 'Couldn’t read the schedule.',
      })
      const game = {
        id: 1,
        date: Date.parse(`${TODAY}T18:00:00Z`),
        awayProTeamId: 2,
        homeProTeamId: 1,
      }
      const games = { [String(MATCHUP.scoringPeriod)]: [game] }
      const proTeams = [
        { id: 1, abbrev: 'Atl', proGamesByScoringPeriod: games },
        { id: 2, abbrev: 'Buf', proGamesByScoringPeriod: games },
        { id: 3, abbrev: 'Chi' },
      ]
      vi.stubGlobal('fetch', () =>
        Promise.resolve(Response.json({ settings: { proTeams } })),
      )
      const schedule = matchupScheduleSchema.parse(
        await read('/fantasy/u1~fl_1/schedule'),
      )
      vi.stubGlobal('fetch', noNetwork)
      expect(schedule.days).toEqual([
        {
          scoringPeriod: MATCHUP.scoringPeriod,
          sportsDay: null,
          games: [
            {
              id: '1',
              startsAt: new Date(game.date).toISOString(),
              tbd: false,
              away: 2,
              home: 1,
            },
          ],
        },
      ])
      // Only the Teams that play.
      expect(schedule.teams.map((t) => t.abbreviation)).toEqual(['ATL', 'BUF'])
      expect(schedule.averages).toBeNull()
      // No Matchup stored yet: no days.
      expect(await read('/fantasy/u1~fl_hoops/schedule')).toEqual({
        teams: [],
        days: [],
        averages: null,
      })
    })

    it('validates a day', async () => {
      for (const query of [
        '',
        '?scoringPeriod=-1',
        '?scoringPeriod=1.5',
        '?scoringPeriod=3&teamId=a',
      ])
        expect(
          await refusal(`/fantasy/u1~fl_1/day${query}`),
          query,
        ).toMatchObject({
          status: 400,
          code: 'bad_request',
        })
    })

    it('says a provider read failed in words, as the web does', async () => {
      const res = await refusal('/fantasy/u1~fl_1/activity')
      expect(res).toMatchObject({ status: 400, code: 'bad_request' })
      expect(res.message).toBe('Couldn’t read the league’s activity from ESPN.')
      // The schema still describes what it answers when it can.
      expect(
        leagueActivitySchema.safeParse({ teams: [], entries: [] }).success,
      ).toBe(true)
    })
  })

  describe('Who Has?', () => {
    beforeAll(async () => {
      const { whoHas } = await import('@/lib/db/schema')
      const encounter = {
        viewerId: 'u1',
        leagueRowId: 'u1~fl_1',
        player: {
          espnId: 4,
          name: 'Some Receiver',
          positionId: 3,
          proTeamId: 2,
        },
        status: 'OUT',
        ownerTeamId: 2,
        options: [
          { teamId: 1, name: 'Mine' },
          { teamId: 2, name: 'B' },
          { teamId: 3, name: 'C' },
          { teamId: 4, name: 'D' },
        ],
        createdAt: new Date().toISOString(),
      }
      await asWritten(state.db)
      await (state.db as AppDb).insert(whoHas).values([
        { ...encounter, id: 'u1~wh_1' },
        { ...encounter, id: 'u1~wh_stale', createdAt: '2026-01-01T00:00:00Z' },
      ] as never)
      const { fantasyLeagues } = await import('@/lib/db/schema')
      const { eq } = await import('drizzle-orm')
      await (state.db as AppDb)
        .update(fantasyLeagues)
        .set({ whoHasEnabled: true })
        .where(eq(fantasyLeagues.id, 'u1~fl_1'))
    })

    it('offers an open encounter, as the web does', async () => {
      const offer = whoHasSchema.parse(await read('/who-has'))
      expect(offer.encounter?.id).toBe('u1~wh_1')
      expect(offer.encounter?.leagueName).toBe('Office League')
      expect(offer.record).toEqual({ right: 0, answered: 0 })
      const fantasy = await provider('fantasy')
      expect(
        (await asWeb(fantasy.getWhoHas_createServerFn_handler)).result,
      ).toEqual(offer)
    })

    it('takes an answer from a Mac with `account`, once per key', async () => {
      const key = crypto.randomUUID()
      const res = await post(
        '/who-has/u1~wh_1/answer',
        { teamId: 2 },
        deviceToken,
        key,
      )
      expect(res.status).toBe(200)
      const answer = whoHasAnswerSchema.parse(await res.json())
      expect(answer).toEqual({
        ownerTeamId: 2,
        record: { right: 1, answered: 1 },
      })

      const again = await post(
        '/who-has/u1~wh_1/answer',
        { teamId: 2 },
        deviceToken,
        key,
      )
      expect(again.headers.get('idempotent-replayed')).toBe('true')
      expect(await again.json()).toEqual(answer)

      // A second answer with a new key keeps the first.
      const second = whoHasAnswerSchema.parse(
        await (await post('/who-has/u1~wh_1/answer', { teamId: 3 })).json(),
      )
      expect(second.record).toEqual({ right: 1, answered: 1 })
      // Answered: not offered again.
      expect(whoHasSchema.parse(await read('/who-has')).encounter).toBeNull()
    })

    it('refuses without `account`, from the cookie, and for no such encounter', async () => {
      const scoped = await post(
        '/who-has/u1~wh_1/answer',
        { teamId: 2 },
        readOnlyDevice,
      )
      expect(scoped.status).toBe(403)
      expect(apiErrorSchema.parse(await scoped.json()).error).toMatchObject({
        code: 'missing_scope',
        scope: 'account',
      })
      const web = await serveApiV1(
        new Request(`${BASE}/api/v1/who-has/u1~wh_1/answer`, {
          method: 'POST',
          headers: { ...cookie, 'idempotency-key': crypto.randomUUID() },
          body: '{"teamId":2}',
        }),
        env,
      )
      expect(web.status).toBe(403)
      const none = await post('/who-has/u1~wh_nope/answer', { teamId: null })
      expect(none.status).toBe(404)
      const bad = await post('/who-has/u1~wh_1/answer', { teamId: 'B' })
      expect(bad.status).toBe(400)
    })
  })
})
