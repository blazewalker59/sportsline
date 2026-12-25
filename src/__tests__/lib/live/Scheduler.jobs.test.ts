/**
 * Scheduler job order, daily backoff and the morning slate, on the real
 * migrations. Each job's work is a stand-in; runJob and staleness are real.
 * Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { memoryCtx } from '../../helpers/durable'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { MemoryCtx } from '../../helpers/durable'
import type { Scheduler as SchedulerClass } from '@/lib/live/Scheduler'
import type * as Slate from '@/lib/sharp/slate'
import type { Database } from '@/lib/db'
import { jobRuns } from '@/lib/db/schema'

const TEN_AM_ET = Date.parse('2026-10-08T14:00:00.000Z')
const NINE_AM_ET = Date.parse('2026-10-08T13:00:00.000Z')
const MINUTE = 60_000

const state = vi.hoisted(() => ({
  db: null as unknown,
  order: [] as Array<string>,
  rosterOk: true,
  schedulesThrow: false,
  trimThrow: false,
  slate: true as boolean | 'throw',
  errors: [] as Array<{
    scope: string
    message: string
    job?: unknown
    notify?: boolean
  }>,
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
  reportError: (
    _env: unknown,
    scope: string,
    error: unknown,
    context?: { job?: unknown },
    options?: { notify?: boolean },
  ) => {
    state.errors.push({
      scope,
      message: error instanceof Error ? error.message : String(error),
      job: context?.job,
      notify: options?.notify ?? true,
    })
    return Promise.resolve()
  },
}))

vi.mock('@/lib/live/schedule', () => ({
  syncSchedules: () => {
    state.order.push('schedules')
    if (state.schedulesThrow) return Promise.reject(new Error('schedule down'))
    return Promise.resolve()
  },
  finishStuckGames: () => {
    state.order.push('stuck-games')
    return Promise.resolve(0)
  },
}))

vi.mock('@/lib/live/roster', () => ({
  syncRoster: (_env: unknown, league: string) => {
    state.order.push(`roster:${league}`)
    return state.rosterOk
      ? Promise.resolve()
      : Promise.reject(new Error(`NHL 400 for ${league}`))
  },
}))

vi.mock('@/lib/live/retention', () => ({
  pruneTimelineChanges: () => {
    state.order.push('change-log')
    return Promise.resolve(0)
  },
  trimRoutinePlays: () => {
    state.order.push('retention')
    if (state.trimThrow) return Promise.reject(new Error('trim down'))
    return Promise.resolve(0)
  },
}))

vi.mock('@/lib/kalshi/sync', () => ({
  pruneHistory: () => {
    state.order.push('prune')
    return Promise.resolve()
  },
}))

vi.mock('@/lib/sharp/slate', async (original) => {
  const mod = await original<typeof Slate>()
  return {
    ...mod,
    publishSlate: () => {
      state.order.push('sharp-slate')
      if (state.slate === 'throw')
        return Promise.reject(new Error('slate down'))
      return Promise.resolve(state.slate)
    },
    recheckSlate: () => {
      state.order.push('sharp-recheck')
      return Promise.resolve(0)
    },
  }
})

vi.mock('@/lib/sharp/trendRecord', () => ({
  trackTrendPicks: () => {
    state.order.push('trend-picks')
    return Promise.resolve()
  },
}))

vi.mock('@/lib/live/startViewerSync', () => ({
  startViewerSync: (_env: unknown, viewerId: string) => {
    state.order.push(`sweep:${viewerId}`)
    return Promise.resolve()
  },
}))

describe.skipIf(!isBun)('Scheduler jobs', () => {
  let Scheduler: typeof SchedulerClass
  let ctx: MemoryCtx
  const env = {
    DB: {},
    VIEWER_SYNC: {
      idFromName: (id: string) => id,
      get: () => ({ start: () => Promise.resolve() }),
    },
  }

  beforeEach(async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(TEN_AM_ET)
    vi.stubGlobal('fetch', () =>
      Promise.reject(new Error('unexpected network fetch')),
    )
    state.db = (await sqliteDb()).db
    state.order = []
    state.rosterOk = true
    state.schedulesThrow = false
    state.trimThrow = false
    state.slate = true
    state.errors = []
    ctx = memoryCtx()
    ;({ Scheduler } = await import('@/lib/live/Scheduler'))
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  function scheduler() {
    return new Scheduler(ctx as never, env as never)
  }

  it('starts the loop once', async () => {
    const loop = scheduler()
    await loop.ensureRunning()
    expect(await ctx.storage.getAlarm()).toBe(TEN_AM_ET)
    vi.setSystemTime(TEN_AM_ET + 5_000)
    await loop.ensureRunning()
    expect(await ctx.storage.getAlarm()).toBe(TEN_AM_ET)
  })

  it('keeps going when one job fails, and retries that job after 15 minutes', async () => {
    state.schedulesThrow = true
    state.rosterOk = false
    state.trimThrow = true
    const loop = scheduler()
    await loop.alarm()
    expect(state.order).toContain('sharp-recheck')
    expect(state.order).not.toContain('prune')
    // A failed trim doesn't hold up the change log.
    expect(state.order).toContain('change-log')
    expect(state.errors.map((error) => error.scope)).toEqual([
      'job:schedules',
      'job:roster',
      'job:roster',
      'job:roster',
      'job:roster',
      'job:roster',
      'job:roster',
      'job:retention',
    ])
    state.schedulesThrow = false
    state.rosterOk = true
    state.trimThrow = false
    state.order = []
    vi.setSystemTime(TEN_AM_ET + 14 * MINUTE)
    await loop.alarm()
    expect(state.order.filter((name) => name.startsWith('roster'))).toEqual([])
    vi.setSystemTime(TEN_AM_ET + 15 * MINUTE)
    state.order = []
    await loop.alarm()
    expect(state.order).toContain('roster:mlb')
    expect(state.order).toContain('retention')
    expect(state.order).toContain('prune')
  })

  it('holds the morning slate until 10am Eastern, then once it publishes', async () => {
    vi.setSystemTime(NINE_AM_ET)
    const loop = scheduler()
    await loop.alarm()
    expect(state.order).not.toContain('sharp-slate')
    vi.setSystemTime(TEN_AM_ET)
    await loop.alarm()
    expect(state.order.filter((name) => name === 'sharp-slate')).toEqual([
      'sharp-slate',
    ])
    state.order = []
    vi.setSystemTime(TEN_AM_ET + 2 * 60 * MINUTE)
    await loop.alarm()
    expect(state.order).not.toContain('sharp-slate')
  })

  it("reports a failing roster once, with the Source's own error", async () => {
    state.rosterOk = false
    await scheduler().alarm()
    const roster = state.errors.filter((e) => e.scope.includes('roster'))
    expect(roster.map((e) => e.scope)).toEqual(roster.map(() => 'job:roster'))
    expect(roster[0].message).toMatch(/^NHL 400 for /)
  })

  it('pushes about a stalled job, but only records a failing one going stale', async () => {
    const db = state.db as Database
    await db.insert(jobRuns).values([
      {
        name: 'roster:nhl',
        everyMs: 60_000,
        lastStartedAt: '2026-10-08T13:50:00.000Z',
        lastOkAt: '2026-10-08T10:00:00.000Z',
        lastErrorAt: '2026-10-08T13:50:00.000Z',
        runs: 9,
        failures: 8,
      },
      {
        name: 'sweep-stalled',
        everyMs: 60_000,
        lastStartedAt: '2026-10-08T10:00:00.000Z',
        lastOkAt: '2026-10-08T10:00:00.000Z',
        runs: 1,
      },
    ])
    // Only the stale check's view of these rows matters here.
    const loop = scheduler()
    await (loop as unknown as { staleCheck: () => Promise<void> }).staleCheck()
    const stale = state.errors.filter((e) => e.scope === 'stale')
    expect(stale.map((e) => [e.job, e.notify])).toEqual([
      ['roster:nhl', false],
      ['sweep-stalled', true],
    ])
  })
})
