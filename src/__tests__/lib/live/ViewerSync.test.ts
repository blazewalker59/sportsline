/**
 * One Viewer's sync loop: which tasks run, how a failure backs off, and
 * when an idle task leaves the health page. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { memoryCtx } from '../../helpers/durable'
import { plansOf } from '../../helpers/queryPlans'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { MemoryCtx } from '../../helpers/durable'
import type { ViewerSync as ViewerSyncClass } from '@/lib/live/ViewerSync'
import type * as CashOutRun from '@/lib/kalshi/cashOutRun'

const NOW = Date.parse('2026-10-08T18:00:00.000Z')
const MINUTE = 60_000

const state = vi.hoisted(() => ({
  db: null as unknown,
  calls: [] as Array<string>,
  fail: '' as string,
}))

vi.mock('cloudflare:workers', () => ({
  DurableObject: class {
    ctx: unknown
    env: unknown
    constructor(ctx: unknown, env: unknown) {
      this.ctx = ctx
      this.env = env
    }
  },
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))

vi.mock('@/lib/ops/errors', () => ({
  reportError: () => Promise.resolve(),
}))

vi.mock('@/lib/kalshi/sync', () => ({
  refreshPrices: () => {
    state.calls.push('prices')
    if (state.fail === 'prices') return Promise.reject(new Error('prices'))
    return Promise.resolve()
  },
  syncAccount: () => {
    state.calls.push('positions')
    if (state.fail === 'positions')
      return Promise.reject(new Error('positions'))
    return Promise.resolve({ open: 0, settled: 0 })
  },
}))

vi.mock('@/lib/fantasy/sync', () => ({
  syncAccount: () => {
    state.calls.push('espn')
    if (state.fail === 'espn') return Promise.reject(new Error('espn'))
    return Promise.resolve(1)
  },
}))

vi.mock('@/lib/fantasy/sleeper/sync', () => ({
  syncAccount: () => {
    state.calls.push('sleeper')
    return Promise.resolve(1)
  },
}))

vi.mock('@/lib/push/predictionAlerts', () => ({
  sendPredictionAlerts: () => {
    state.calls.push('alerts')
    return Promise.resolve()
  },
}))

vi.mock('@/lib/agents/reconcile', () => ({
  reconcileTrades: () => {
    state.calls.push('trades')
    return Promise.resolve(1)
  },
}))
vi.mock('@/lib/kalshi/cashOutRun', async (original) => ({
  ...(await original<typeof CashOutRun>()),
  reconcileCashOuts: () => {
    state.calls.push('cash outs')
    return Promise.resolve(1)
  },
}))

describe.skipIf(!isBun)('ViewerSync', () => {
  let ViewerSync: typeof ViewerSyncClass
  let ctx: MemoryCtx
  let sqlite: { run: (sql: string) => void }

  beforeEach(async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(NOW)
    vi.stubGlobal('fetch', () =>
      Promise.reject(new Error('unexpected network fetch')),
    )
    const fresh = await sqliteDb()
    sqlite = fresh.sqlite
    state.db = fresh.db
    state.calls = []
    state.fail = ''
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0)",
    )
    ctx = memoryCtx()
    ;({ ViewerSync } = await import('@/lib/live/ViewerSync'))
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  function sync() {
    return new ViewerSync(ctx as never, { DB: {} } as never)
  }

  it('gives each kind of refresh four a minute, remembered across evictions', async () => {
    // A new object each time, over the same storage.
    for (let i = 0; i < 4; i++)
      expect(await sync().hitRefresh('predictions')).toBe(0)
    vi.setSystemTime(NOW + 20_000)
    expect(await sync().hitRefresh('predictions')).toBe(40)
    expect(await sync().hitRefresh('fantasy')).toBe(0)
    vi.setSystemTime(NOW + MINUTE)
    expect(await sync().hitRefresh('predictions')).toBe(0)
  })

  it('never holds a sale’s refresh back for the Viewer’s own, or another sale’s', async () => {
    for (let i = 0; i < 5; i++) await sync().hitRefresh('predictions')
    expect(await sync().hitRefresh('predictions')).toBeGreaterThan(0)
    for (let sale = 0; sale < 10; sale++)
      expect(await sync().hitRefresh('predictions', `s${sale}`)).toBe(0)
    // One sale can't be used to ask without end.
    for (let i = 0; i < 3; i++) await sync().hitRefresh('predictions', 's0')
    expect(await sync().hitRefresh('predictions', 's0')).toBe(60)
    expect(await sync().hitRefresh('predictions', 's1')).toBe(0)
  })

  it('backs off a failing ESPN sync, then returns to its interval', async () => {
    sqlite.run(
      "INSERT INTO espn_accounts (viewer_id,swid_ciphertext,swid_iv,s2_ciphertext,s2_iv,status,connected_at) VALUES ('u1','s','i','s2','i','ok','2026-10-01T00:00:00Z')",
    )
    const loop = sync()
    await loop.start('u1')
    state.fail = 'espn'
    await loop.alarm()
    expect(state.calls).toEqual(['espn'])
    state.calls = []
    vi.setSystemTime(NOW + 4 * MINUTE - 1)
    await loop.alarm()
    expect(state.calls).toEqual([])
    vi.setSystemTime(NOW + 4 * MINUTE)
    await loop.alarm()
    expect(state.calls).toEqual(['espn'])
    state.fail = ''
    state.calls = []
    vi.setSystemTime(NOW + 4 * MINUTE + 8 * MINUTE)
    await loop.alarm()
    expect(state.calls).toEqual(['espn'])
    const tasks = await ctx.storage.get<{
      espn: { dueAt: number; failures: number }
    }>('tasks')
    expect(tasks?.espn.failures).toBe(0)
    expect(tasks?.espn.dueAt).toBe(NOW + 12 * MINUTE + 2 * MINUTE)
  })

  it('reads Matchups every thirty seconds while a Game is live in a League their Fantasy leagues play in', async () => {
    sqlite.run(
      "INSERT INTO espn_accounts (viewer_id,swid_ciphertext,swid_iv,s2_ciphertext,s2_iv,status,connected_at) VALUES ('u1','s','i','s2','i','ok','2026-10-01T00:00:00Z')",
    )
    sqlite.run(
      "INSERT INTO fantasy_leagues (id,viewer_id,sport,league_id,season,name,updated_at) VALUES ('u1~football~7','u1','football','7',2026,'Office','x')",
    )
    sqlite.run(
      "INSERT INTO teams (id,league,name,abbreviation) VALUES ('tm_sf','nfl','San Francisco 49ers','SF'),('tm_wsh','nfl','Washington Commanders','WSH'),('tm_nyy','mlb','New York Yankees','NYY'),('tm_bos','mlb','Boston Red Sox','BOS')",
    )
    // A live Game in another League doesn't count.
    sqlite.run(
      "INSERT INTO games (id,league,sports_day,starts_at,status,away_team_id,home_team_id,updated_at) VALUES ('gm_mlb','mlb','2026-10-08','2026-10-08T17:00:00Z','live','tm_nyy','tm_bos',''),('gm_nfl','nfl','2026-10-08','2026-10-08T17:00:00Z','scheduled','tm_sf','tm_wsh','')",
    )
    const plans = plansOf(sqlite, 'from "games"')
    const loop = sync()
    await loop.start('u1')
    await loop.alarm()
    const dueAt = async () =>
      (await ctx.storage.get<{ espn: { dueAt: number } }>('tasks'))?.espn.dueAt
    expect(await dueAt()).toBe(NOW + 2 * MINUTE)

    sqlite.run("UPDATE games SET status = 'live' WHERE id = 'gm_nfl'")
    vi.setSystemTime(NOW + 2 * MINUTE)
    await loop.alarm()
    expect(await dueAt()).toBe(NOW + 2 * MINUTE + 30_000)

    // Asked at every wake, so it reads only the Games on now.
    expect(plans()).toEqual([
      expect.stringContaining('USING INDEX games_live_idx (league=?)'),
    ])

    // A disabled league doesn't count either.
    sqlite.run('UPDATE fantasy_leagues SET enabled = 0')
    vi.setSystemTime(NOW + 2 * MINUTE + 30_000)
    await loop.alarm()
    expect(await dueAt()).toBe(NOW + 4 * MINUTE + 30_000)
  })

  it('settles a cash out left in flight', async () => {
    const loop = sync()
    await loop.start('u1')
    await loop.alarm()
    expect(state.calls).toEqual([])
    sqlite.run(
      "INSERT INTO cash_outs (id,viewer_id,prediction_id,market_ticker,title,kind,side,count,method,limit_cents,status,created_at,sent_at,updated_at) VALUES ('c1','u1','p1','KX-1','Yankees','single','yes',10,'order',52,'unknown','2026-10-08T17:00:00Z','2026-10-08T17:00:00Z','2026-10-08T17:00:00Z')",
    )
    await loop.syncNow('u1')
    await loop.alarm()
    expect(state.calls).toEqual(['trades', 'cash outs'])
  })

  it('stops, keeping nothing, once its Viewer has no account', async () => {
    sqlite.run(
      "INSERT INTO espn_accounts (viewer_id,swid_ciphertext,swid_iv,s2_ciphertext,s2_iv,status,connected_at) VALUES ('u1','s','i','s2','i','ok','2026-10-01T00:00:00Z')",
    )
    const loop = sync()
    await loop.start('u1')
    await loop.alarm()
    expect(state.calls).toEqual(['espn'])
    state.calls = []
    sqlite.run("DELETE FROM user WHERE id = 'u1'")
    await loop.alarm()
    expect(state.calls).toEqual([])
    expect(ctx.data.size).toBe(0)
    // The app still open somewhere can't start it again.
    await loop.start('u1')
    expect(ctx.data.size).toBe(0)
    expect(await ctx.storage.getAlarm()).toBeNull()
  })
})
