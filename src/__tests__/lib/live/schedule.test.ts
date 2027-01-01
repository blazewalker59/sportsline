import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ne } from 'drizzle-orm'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'
import type { ScheduledGame } from '@/lib/model/types'
import {
  BACKFILL_SPACING_MS,
  finishStuckGames,
  needsTracking,
  syncDay,
  syncLeague,
} from '@/lib/live/schedule'
import { games, teams } from '@/lib/db/schema'

const state = vi.hoisted(() => ({
  db: null as unknown,
  scheduled: [] as Array<ScheduledGame>,
  /** How many times the Source's schedule was read. */
  reads: 0,
  /** Statements in each batch syncLeague sends. */
  batches: [] as Array<number>,
  reported: [] as Array<{ scope: string; context: unknown }>,
  /** The Source's schedule fails with this, when set. */
  scheduleError: null as Error | null,
}))

vi.mock('@/lib/ops/errors', () => ({
  reportError: (
    _env: unknown,
    scope: string,
    _e: unknown,
    context: unknown,
  ) => {
    state.reported.push({ scope, context })
    return Promise.resolve()
  },
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))

vi.mock('@/lib/sources', () => ({
  ACTIVE_LEAGUES: ['nfl'],
  sourceFor: () => ({
    source: 'espn',
    schedule: () => {
      state.reads++
      if (state.scheduleError) return Promise.reject(state.scheduleError)
      return Promise.resolve(state.scheduled)
    },
  }),
}))

const now = new Date('2026-10-01T23:00:00Z')

describe('needsTracking', () => {
  it('tracks live and delayed Games', () => {
    expect(needsTracking({ status: 'live', startsAt: '' }, 'live', now)).toBe(
      true,
    )
    expect(
      needsTracking({ status: 'delayed', startsAt: '' }, 'live', now),
    ).toBe(true)
  })

  it('wakes scheduled Games only inside the warmup window', () => {
    expect(
      needsTracking(
        { status: 'scheduled', startsAt: '2026-10-01T23:10:00Z' },
        undefined,
        now,
      ),
    ).toBe(true)
    expect(
      needsTracking(
        { status: 'scheduled', startsAt: '2026-10-02T01:00:00Z' },
        undefined,
        now,
      ),
    ).toBe(false)
  })

  it('backfills a finished Game once, then leaves it alone', () => {
    expect(needsTracking({ status: 'final', startsAt: '' }, 'live', now)).toBe(
      true,
    )
    expect(
      needsTracking({ status: 'final', startsAt: '' }, undefined, now),
    ).toBe(true)
    expect(needsTracking({ status: 'final', startsAt: '' }, 'final', now)).toBe(
      false,
    )
  })
})

function game(
  n: number,
  overrides: Partial<ScheduledGame> = {},
): ScheduledGame {
  return {
    league: 'nfl',
    sourceGameId: `g${n}`,
    status: 'scheduled',
    startsAt: '2026-10-02T17:00:00.000Z',
    sportsDay: '2026-10-01',
    away: {
      sourceId: `a${n}`,
      name: `Away ${n}`,
      abbreviation: `A${n}`,
      logoUrl: `https://logos/a${n}.png`,
    },
    home: {
      sourceId: `h${n}`,
      name: `Home ${n}`,
      abbreviation: `H${n}`,
      logoUrl: `https://logos/h${n}.png`,
    },
    score: { away: 0, home: 0 },
    ...overrides,
  }
}

describe.skipIf(!isBun)('syncLeague', () => {
  let tracked: Array<{ gameId: string; delayMs: number | undefined }>
  let env: CloudflareEnv
  let db: Awaited<ReturnType<typeof sqliteDb>>['db']
  let sqlite: Awaited<ReturnType<typeof sqliteDb>>['sqlite']
  /** Games whose LiveGame fails to wake. */
  let failing: Set<string>

  beforeEach(async () => {
    ;({ db, sqlite } = await sqliteDb())
    const batch = db.batch
    db.batch = (queries) => {
      state.batches.push(queries.length)
      return batch(queries)
    }
    state.db = db
    state.batches = []
    state.reported = []
    tracked = []
    failing = new Set()
    env = {
      DB: {},
      LIVE_GAME: {
        idFromName: (name: string) => name,
        get: (gameId: string) => ({
          track: (_game: unknown, delayMs?: number) => {
            tracked.push({ gameId, delayMs })
            return failing.has(gameId)
              ? Promise.reject(new Error('storage operation exceeded timeout'))
              : Promise.resolve()
          },
        }),
      },
    } as unknown as CloudflareEnv
  })

  const sync = (day = '2026-10-01') => syncLeague(env, 'nfl', day, now)

  it('rewrites nothing when the schedule has not changed', async () => {
    state.scheduled = [game(1), game(2)]
    await sync()
    expect(await db.select().from(games)).toHaveLength(2)
    const before = await db.select().from(games)

    state.batches = []
    await sync()
    expect(state.batches).toEqual([])
    expect(await db.select().from(games)).toEqual(before)
  })

  it('writes only the Games and Teams that changed', async () => {
    state.scheduled = [game(1), game(2)]
    await sync()

    const later = new Date('2026-10-01T23:05:00Z')
    state.scheduled = [
      game(1, { startsAt: '2026-10-02T18:00:00.000Z' }),
      game(2, {
        home: { ...game(2).home, logoUrl: 'https://logos/new.png' },
      }),
    ]
    state.batches = []
    await syncLeague(env, 'nfl', '2026-10-01', later)
    // One Game update and one Team upsert.
    expect(state.batches).toEqual([2])
    const rows = await db.select().from(games).orderBy(games.startsAt)
    expect(rows.map((r) => [r.startsAt, r.updatedAt])).toEqual([
      ['2026-10-02T17:00:00Z', now.toISOString()],
      ['2026-10-02T18:00:00Z', later.toISOString()],
    ])
    const logos = (await db.select().from(teams)).map((t) => t.logoUrl)
    expect(logos).toContain('https://logos/new.png')
    expect(logos).not.toContain('https://logos/h2.png')
  })

  it('reads a college slate only for what someone opted into', async () => {
    const college = (n: number) =>
      game(n, { league: 'cfb', status: 'live', startsAt: now.toISOString() })
    state.scheduled = [college(1), college(2), college(3)]
    state.reads = 0
    const syncCfb = (options = {}) =>
      syncLeague(env, 'cfb', '2026-10-01', now, options)

    // Nothing opted into: the Source isn't asked, nothing is stored.
    await syncCfb()
    expect(state.reads).toBe(0)
    expect(await db.select().from(games)).toHaveLength(0)
    expect(tracked).toEqual([])

    // A followed team (known from the nightly team list): its Game only.
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO teams (id, league, name, abbreviation) VALUES ('tm_h2', 'cfb', 'Home 2', 'H2')",
    )
    sqlite.run(
      "INSERT INTO source_ids (entity, source, source_id, internal_id) VALUES ('team', 'espn', 'h2', 'tm_h2')",
    )
    sqlite.run(
      "INSERT INTO follows (viewer_id,kind,target,created_at) VALUES ('u1','team','tm_h2','2026-10-01T00:00:00Z')",
    )
    await syncCfb()
    expect(state.reads).toBe(1)
    const stored = async () =>
      (await db.select().from(games)).map((g) => g.homeTeamId)
    expect(await stored()).toEqual(['tm_h2'])
    expect(tracked).toHaveLength(1)

    // A Prediction being matched stores just its Game's candidates…
    await syncCfb({ keep: (g: ScheduledGame) => g.sourceGameId === 'g1' })
    expect(await stored()).toHaveLength(2)
    const [g1] = await db
      .select()
      .from(games)
      .where(ne(games.homeTeamId, 'tm_h2'))
    // …tracked only once that Prediction is open.
    expect(tracked.map((t) => t.gameId)).not.toContain(g1.id)
    sqlite.run(
      "INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('u1~p1','u1','M1','single','yes','One',1,1,'open','2026-10-01T00:00:00Z','2026-10-01T00:00:00Z')",
    )
    sqlite.run(
      `INSERT INTO prediction_legs (prediction_id,position,market_ticker,event_ticker,side,title,game_id) VALUES ('u1~p1',0,'M1','E1','yes','One','${g1.id}')`,
    )
    tracked = []
    await syncCfb()
    expect(tracked.map((t) => t.gameId)).toContain(g1.id)
    expect(tracked).toHaveLength(2)
    // Game 3, which nobody opted into, was never stored.
    expect(await db.select().from(games)).toHaveLength(2)

    // Opened from its Team page: stored, and tracked, that one Game.
    tracked = []
    await syncCfb({
      keep: (g: ScheduledGame) => g.sourceGameId === 'g3',
      optIn: true,
    })
    expect(await db.select().from(games)).toHaveLength(3)
    expect(tracked).toHaveLength(1)
  })

  it('keeps a college Game nobody watches up to date, and has it finished', async () => {
    // Opened from a Team page the day before: stored, too early to track.
    const cbb = (o: Partial<ScheduledGame> = {}) =>
      game(1, { league: 'cbb', ...o })
    const minute = () => syncLeague(env, 'cbb', '2026-10-01', now)
    const row = async () => (await db.select().from(games))[0]
    state.scheduled = [cbb()]
    await syncLeague(env, 'cbb', '2026-10-01', now, {
      keep: (g) => g.sourceGameId === 'g1',
      optIn: true,
    })
    expect(tracked).toEqual([])

    // Live, with nobody opted in: no LiveGame, so the score is kept here.
    for (const score of [
      { away: 0, home: 0 },
      { away: 40, home: 38 },
    ]) {
      state.scheduled = [cbb({ status: 'live', score })]
      await minute()
      expect(await row()).toMatchObject({
        status: 'live',
        awayScore: score.away,
        homeScore: score.home,
      })
    }
    expect(tracked).toEqual([])

    // Over: a LiveGame is woken to record it, until it has.
    state.scheduled = [cbb({ status: 'final', score: { away: 83, home: 87 } })]
    await minute()
    await minute()
    expect(tracked).toHaveLength(2)
    expect((await row()).status).toBe('live')
    sqlite.run("UPDATE games SET status = 'final'")
    await minute()
    expect(tracked).toHaveLength(2)
  })

  it('leaves it to a LiveGame to make a Game final', async () => {
    state.scheduled = [game(1)]
    await sync()
    // The sync missed the whole Game; its LiveGame hasn't managed a poll.
    state.scheduled = [game(1, { status: 'final' })]
    await sync()
    await sync()
    expect((await db.select().from(games))[0].status).toBe('scheduled')
    expect(tracked).toHaveLength(2)
  })

  describe('finishStuckGames', () => {
    const DAYS_AGO = '2026-09-20'
    const stuckGame = (n: number, o: Partial<ScheduledGame> = {}) =>
      game(n, {
        status: 'live',
        sportsDay: DAYS_AGO,
        startsAt: `${DAYS_AGO}T18:00:00Z`,
        ...o,
      })

    it.each(['nfl', 'cbb'] as const)(
      'wakes a %s Game left live for days, and only it',
      async (league) => {
        state.scheduled = [
          stuckGame(1, { league }),
          stuckGame(2, { league, status: 'final' }),
        ]
        await syncLeague(env, league, DAYS_AGO, now, { keep: () => true })
        tracked = []
        const [{ id }] = await db
          .select()
          .from(games)
          .where(ne(games.status, 'final'))
        state.scheduled = [1, 2, 3].map((n) =>
          stuckGame(n, { league, status: 'final' }),
        )
        expect(await finishStuckGames(env, now)).toBe(1)
        expect(tracked).toEqual([{ gameId: id, delayMs: 0 }])
        // Game 3 wasn't stored on the way.
        expect(await db.select().from(games)).toHaveLength(2)
        // Its LiveGame finished it: nothing left, and nothing asked.
        sqlite.run("UPDATE games SET status = 'final'")
        state.reads = 0
        expect(await finishStuckGames(env, now)).toBe(0)
        expect(state.reads).toBe(0)
      },
    )

    it('leaves a Game that started within twelve hours alone', async () => {
      state.scheduled = [
        game(1, {
          status: 'live',
          startsAt: new Date(now.getTime() - 11 * 3_600_000).toISOString(),
        }),
      ]
      await sync()
      state.reads = 0
      expect(await finishStuckGames(env, now)).toBe(0)
      expect(state.reads).toBe(0)
    })

    it('says so when the Source has nothing to finish it with', async () => {
      state.scheduled = [stuckGame(1)]
      await sync(DAYS_AGO)
      tracked = []
      state.scheduled = []
      expect(await finishStuckGames(env, now)).toBe(1)
      expect(tracked).toEqual([])
      expect(state.reported).toHaveLength(1)
    })
  })

  it('leaves a Game its LiveGame owns alone, and keeps waking it', async () => {
    state.scheduled = [game(1, { status: 'live' })]
    await sync()
    const [row] = await db.select().from(games)
    expect(tracked).toEqual([{ gameId: row.id, delayMs: 0 }])

    state.scheduled = [game(1, { status: 'live', score: { away: 7, home: 0 } })]
    state.batches = []
    await sync()
    expect(state.batches).toEqual([])
    expect(tracked).toHaveLength(2)
  })

  it('moves a scheduled Game to live, then stops writing it', async () => {
    state.scheduled = [game(1)]
    await sync()
    state.scheduled = [game(1, { status: 'live' })]
    await sync()
    expect((await db.select().from(games))[0].status).toBe('live')
    expect(tracked).toHaveLength(1)
  })

  it('syncs a day with more Games than a statement can bind', async () => {
    state.scheduled = Array.from({ length: 120 }, (_, i) => game(i))
    await sync()
    expect(await db.select().from(games)).toHaveLength(120)
    state.scheduled = Array.from({ length: 120 }, (_, i) =>
      game(i, { startsAt: '2026-10-02T18:00:00.000Z' }),
    )
    await sync()
    const rows = await db.select().from(games)
    expect(rows.every((r) => r.startsAt === '2026-10-02T18:00:00Z')).toBe(true)
  })

  it('stores every start time in one form, and leaves an equal one alone', async () => {
    state.scheduled = [
      game(1, { startsAt: '2026-10-02T18:00Z' }),
      game(2, { startsAt: '2026-10-02T18:00:30.250Z' }),
      game(3, { startsAt: '2026-10-02T14:00:00-04:00' }),
    ]
    await sync()
    const starts = async () =>
      (await db.select().from(games)).map((r) => r.startsAt).sort()
    expect(await starts()).toEqual([
      '2026-10-02T18:00:00Z',
      '2026-10-02T18:00:00Z',
      '2026-10-02T18:00:30Z',
    ])
    // The same times in another Source form: nothing to write.
    state.scheduled = [
      game(1, { startsAt: '2026-10-02T18:00:00.000Z' }),
      game(2, { startsAt: '2026-10-02T18:00:30Z' }),
      game(3, { startsAt: '2026-10-02T18:00Z' }),
    ]
    state.batches = []
    await sync()
    expect(state.batches).toEqual([])
  })

  it('reports a LiveGame that fails to wake by its Game, and wakes the rest', async () => {
    state.scheduled = [game(1, { status: 'live' }), game(2, { status: 'live' })]
    await sync()
    const [first] = await db.select().from(games).orderBy(games.startsAt)
    failing.add(first.id)
    tracked = []
    await sync()
    expect(tracked).toHaveLength(2)
    expect(state.reported).toEqual([
      {
        scope: 'live-game-track',
        context: expect.objectContaining({ league: 'nfl', gameId: first.id }),
      },
    ])
  })

  it('spaces out the first polls of a past day of Finals', async () => {
    state.scheduled = [
      ...Array.from({ length: 4 }, (_, i) =>
        game(i, { status: 'final', score: { away: 3, home: 10 } }),
      ),
      game(9, { status: 'live' }),
    ]
    await sync()
    expect(tracked.map((t) => t.delayMs).sort((a, b) => a! - b!)).toEqual([
      0,
      0,
      BACKFILL_SPACING_MS,
      2 * BACKFILL_SPACING_MS,
      3 * BACKFILL_SPACING_MS,
    ])
  })
})

describe.skipIf(!isBun)('syncDay failures', () => {
  const env = { DB: {}, LIVE_GAME: {} } as unknown as CloudflareEnv
  const at = (minutes: number) =>
    new Date(Date.parse('2026-12-19T16:45:00Z') + minutes * 60_000)

  beforeEach(async () => {
    state.db = (await sqliteDb()).db
    state.scheduled = []
    state.scheduleError = null
    state.reported = []
    // A success clears any failing run left by an earlier test.
    await syncDay(env, '2026-12-19', at(-1))
  })

  it("rides out ESPN's 403 bursts, reporting only one that lasts", async () => {
    state.scheduleError = new Error(
      'ESPN 403 for https://site.api.espn.com/apis/site/v2/sports/football/nfl/scoreboard?dates=20261219',
    )
    await syncDay(env, '2026-12-19', at(0))
    await syncDay(env, '2026-12-19', at(9))
    expect(state.reported).toEqual([])
    await syncDay(env, '2026-12-19', at(15))
    expect(state.reported.map((r) => r.scope)).toEqual(['schedule'])
  })

  it('starts the grace afresh once the Source answers again', async () => {
    state.scheduleError = new Error('ESPN 403 for https://x/scoreboard')
    await syncDay(env, '2026-12-19', at(0))
    state.scheduleError = null
    await syncDay(env, '2026-12-19', at(10))
    state.scheduleError = new Error('ESPN 403 for https://x/scoreboard')
    await syncDay(env, '2026-12-19', at(16))
    expect(state.reported).toEqual([])
  })

  it('still reports anything else straight away', async () => {
    state.scheduleError = new Error('ESPN 404 for https://x/scoreboard')
    await syncDay(env, '2026-12-19', at(0))
    expect(state.reported.map((r) => r.scope)).toEqual(['schedule'])
  })
})
