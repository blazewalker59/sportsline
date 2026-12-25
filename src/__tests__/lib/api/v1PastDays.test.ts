/**
 * `POST /api/v1/sports-days/{day}/ensure` in process, on the real
 * migrations: a day no one has opened is loaded from the Sources once, as
 * the web does it. The Sources' schedules are stand-ins. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import { ensuredDaySchema } from '@/lib/api/schemasExtras'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'
import { ACTIVE_LEAGUES } from '@/lib/sources'
import { BACKFILL_DAYS } from '@/lib/timeline/days'

type Opened = Awaited<ReturnType<typeof sqliteDb>>

const state = vi.hoisted(() => ({
  db: null as unknown,
  sync: (_league: string, _day: string): Promise<void> => Promise.resolve(),
  synced: [] as Array<string>,
  reported: [] as Array<string>,
}))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: (_env: unknown, scope: string) => {
    state.reported.push(scope)
    return Promise.resolve()
  },
}))
vi.mock('@/lib/auth/server', () => ({
  getAuth: () => ({
    api: {
      getSession: ({ headers }: { headers: Headers }) =>
        Promise.resolve(
          headers.has('cookie')
            ? { user: { id: 'u1', name: 'V', email: 'v@example.com' } }
            : null,
        ),
    },
  }),
}))
vi.mock('@/lib/live/schedule', () => ({
  syncLeague: (_env: unknown, league: string, day: string) => {
    state.synced.push(league)
    return state.sync(league, day)
  },
}))

const env = {
  DB: {},
  VIEWER_SYNC: {
    idFromName: (id: string) => id,
    get: () => ({ hitRate: () => Promise.resolve(0) }),
  },
} as unknown as CloudflareEnv
const DAY = shiftSportsDay(sportsDayOf(new Date()), -3)

describe.skipIf(!isBun)('POST /api/v1/sports-days/{day}/ensure', () => {
  let serveApiV1: typeof ServeApiV1
  let sqlite: Opened['sqlite']
  let device = ''
  let agent = ''
  let n = 0

  const ensure = (day: string, headers?: Record<string, string>) =>
    serveApiV1(
      new Request(`https://sportsline.dev/api/v1/sports-days/${day}/ensure`, {
        method: 'POST',
        headers: headers ?? {
          authorization: `Bearer ${device}`,
          'idempotency-key': `ensure-${n++}-key`,
        },
      }),
      env,
    )
  const answer = async (day: string) => {
    const res = await ensure(day)
    expect(res.status).toBe(200)
    return ensuredDaySchema.parse(await res.json())
  }
  /** A Source with one finished NFL Game that day. */
  const oneGame = (league: string, day: string) => {
    if (league === 'nfl')
      sqlite.run(
        `INSERT OR IGNORE INTO games (id, league, sports_day, starts_at, status, away_team_id, home_team_id, updated_at) VALUES ('gm_1','nfl','${day}','${day}T17:00:00Z','final','tm_a','tm_b','')`,
      )
    return Promise.resolve()
  }

  beforeEach(async () => {
    const opened = await sqliteDb()
    state.db = opened.db
    sqlite = opened.sqlite
    state.synced = []
    state.reported = []
    state.sync = oneGame
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO teams (id, league, name, abbreviation) VALUES ('tm_a','nfl','A','A'),('tm_b','nfl','B','B')",
    )
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
    const { createToken } = await import('@/lib/agents/tokens')
    device = (
      await createToken(
        opened.db as never,
        'u1',
        'Phone',
        [],
        new Date(),
        'device',
      )
    ).token
    agent = (await createToken(opened.db as never, 'u1', 'Agent')).token
  })

  it('loads a day no one has opened, once', async () => {
    expect(await answer(DAY)).toEqual({ games: 1, loading: true })
    expect(state.synced).toEqual([...ACTIVE_LEAGUES])
    // Stored now: nothing is asked of the Sources again.
    expect(await answer(DAY)).toEqual({ games: 1, loading: false })
    expect(state.synced).toHaveLength(ACTIVE_LEAGUES.length)
  })

  it('remembers a day with no Games', async () => {
    state.sync = () => Promise.resolve()
    expect(await answer(DAY)).toEqual({ games: 0, loading: false })
    expect(await answer(DAY)).toEqual({ games: 0, loading: false })
    expect(state.synced).toHaveLength(ACTIVE_LEAGUES.length)
  })

  it('answers with what loaded when a Source fails, and reports it', async () => {
    state.sync = (league, day) =>
      league === 'nhl'
        ? Promise.reject(new Error('NHL 500 for https://x/1'))
        : oneGame(league, day)
    expect(await answer(DAY)).toEqual({ games: 1, loading: true })
    expect(state.reported).toEqual(['schedule'])
  })

  it('leaves today, days ahead and days too old alone', async () => {
    const today = sportsDayOf(new Date())
    for (const day of [
      today,
      shiftSportsDay(today, 1),
      shiftSportsDay(today, -BACKFILL_DAYS - 1),
    ])
      expect(await answer(day)).toEqual({ games: 0, loading: false })
    expect(state.synced).toEqual([])
  })

  it('refuses a day that isn’t one, and anyone but a device', async () => {
    for (const day of ['yesterday', '2026-13-45', '2026-1-1'])
      expect((await ensure(day)).status).toBe(400)
    const key = { 'idempotency-key': 'someone-else-1' }
    expect((await ensure(DAY, key)).status).toBe(401)
    expect(
      (await ensure(DAY, { ...key, authorization: `Bearer ${agent}` })).status,
    ).toBe(403)
    expect((await ensure(DAY, { ...key, cookie: 'session=good' })).status).toBe(
      403,
    )
    expect(state.synced).toEqual([])
  })
})
