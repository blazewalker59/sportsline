/**
 * The Live Activity Durable Object end to end on a real (SQLite) database,
 * with Hark faked at `fetch`: owner gating, the first start, a LiveGame's
 * signal becoming an update, and the webhook never reaching a log. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { memoryCtx } from '../../helpers/durable'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type * as Errors from '@/lib/ops/errors'
import type { MemoryCtx } from '../../helpers/durable'
import type { LiveActivity as LiveActivityClass } from '@/lib/liveActivity/LiveActivity'

const NOW = Date.parse('2026-12-06T20:00:00.000Z')
const HOOK = 'https://hark.fyi/hooks/whk_SECRETtoken123'

const state = vi.hoisted(() => ({
  db: null as unknown,
  reported: [] as Array<string>,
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

vi.mock('@/lib/ops/errors', async (original) => ({
  ...(await original<typeof Errors>()),
  reportError: (_env: unknown, _scope: string, error: Error) => {
    state.reported.push(error.message)
    return Promise.resolve()
  },
}))

interface HarkCall {
  url: string
  method: string
  body: Record<string, unknown>
}

describe.skipIf(!isBun)('LiveActivity', () => {
  let LiveActivity: typeof LiveActivityClass
  let ctx: MemoryCtx
  let sqlite: { run: (sql: string) => void }
  let hark: Array<HarkCall>
  let watched: Array<[string, string, number]>
  let logs: Array<string>

  beforeEach(async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(NOW)
    hark = []
    watched = []
    logs = []
    state.reported = []
    vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
      if (!url.startsWith(HOOK))
        return Promise.reject(new Error(`unexpected fetch ${url}`))
      hark.push({
        url,
        method: init.method!,
        body: JSON.parse(String(init.body)),
      })
      return Promise.resolve(
        new Response(
          JSON.stringify({
            ok: true,
            activityId: 'act_1',
            sequence: hark.length,
            accepted: 1,
          }),
          {
            status:
              init.method === 'POST' && url.endsWith('/live-activities')
                ? 201
                : 200,
          },
        ),
      )
    })
    for (const level of ['log', 'warn', 'error'] as const)
      vi.spyOn(console, level).mockImplementation((...args: Array<unknown>) => {
        logs.push(
          args
            .map((a) => (typeof a === 'string' ? a : JSON.stringify(a)))
            .join(' '),
        )
      })
    const fresh = await sqliteDb()
    sqlite = fresh.sqlite
    state.db = fresh.db
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('owner','O','owner@example.com',1,0,0), ('friend','F','friend@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO teams (id,league,name,abbreviation) VALUES ('kc','nfl','Kansas City Chiefs','KC'), ('den','nfl','Denver Broncos','DEN')",
    )
    sqlite.run(
      `INSERT INTO games (id,league,sports_day,starts_at,status,away_team_id,home_team_id,away_score,home_score,situation,updated_at)
       VALUES ('g1','nfl','2026-12-06','2026-12-06T18:00:00Z','live','kc','den',7,3,'{"segmentLabel":"Q2 8:00","detail":{}}','x')`,
    )
    for (const viewer of ['owner', 'friend']) {
      sqlite.run(
        `INSERT INTO follows (viewer_id,kind,target,created_at) VALUES ('${viewer}','team','kc','x')`,
      )
      sqlite.run(
        `INSERT INTO live_activity_settings (viewer_id,mode,style,updated_at) VALUES ('${viewer}','auto','hero','x')`,
      )
    }
    ctx = memoryCtx()
    ;({ LiveActivity } = await import('@/lib/liveActivity/LiveActivity'))
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  function activity() {
    const env = {
      DB: {},
      ADMIN_EMAILS: 'owner@example.com',
      HARK_WEBHOOK_URL: HOOK,
      LIVE_GAME: {
        idFromName: (name: string) => name,
        get: (gameId: string) => ({
          watchActivity: (viewerId: string, until: number) => {
            watched.push([gameId, viewerId, until])
            return Promise.resolve()
          },
        }),
      },
    }
    return new LiveActivity(ctx as never, env as never)
  }

  it('starts the owner’s card for a followed live Game and watches it', async () => {
    const a = activity()
    await a.ensure('owner')
    await a.alarm()
    expect(hark).toHaveLength(1)
    expect(hark[0]).toMatchObject({
      url: `${HOOK}/live-activities`,
      method: 'POST',
      body: {
        title: 'KC @ DEN',
        status: 'KC 7 – 3 DEN · Q2 8:00',
        key: 'sportsline-owner',
        replace: false,
        style: 'hero',
      },
    })
    expect(watched).toEqual([['g1', 'owner', NOW + 3 * 60_000]])
    expect(await a.status()).toMatchObject({
      showing: 'KC @ DEN',
      focus: 'game:g1',
    })
    // Next look in a minute while something's live.
    expect(ctx.alarmSets.at(-1)).toBe(NOW + 60_000)
  })

  it('turns a LiveGame’s signal into a paced update', async () => {
    const a = activity()
    await a.ensure('owner')
    await a.alarm()
    vi.setSystemTime(NOW + 25_000)
    await a.onGame({
      gameId: 'g1',
      status: 'live',
      score: { away: 14, home: 3 },
      segmentLabel: 'Q2 4:10',
      play: {
        id: 'p9',
        headline: 'Touchdown',
        text: 'Mahomes to Kelce',
        at: NOW + 25_000,
      },
    })
    expect(hark).toHaveLength(2)
    expect(hark[1]).toMatchObject({
      url: `${HOOK}/live-activities/act_1`,
      method: 'PATCH',
      body: {
        status: 'KC 14 – 3 DEN · Q2 4:10',
        detail: 'Touchdown: Mahomes to Kelce',
      },
    })
  })

  it('retries an update no iPhone took, and says so', async () => {
    const a = activity()
    await a.ensure('owner')
    await a.alarm()
    vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
      hark.push({
        url,
        method: init.method!,
        body: JSON.parse(String(init.body)),
      })
      return Promise.resolve(
        new Response(
          JSON.stringify({
            ok: true,
            activityId: 'act_1',
            sequence: 2,
            accepted: 0,
          }),
        ),
      )
    })
    vi.setSystemTime(NOW + 25_000)
    // LiveGame records the change in D1 before it signals.
    sqlite.run(
      `UPDATE games SET away_score=14, situation='{"segmentLabel":"Q2 4:10","detail":{}}'`,
    )
    const signal = {
      gameId: 'g1',
      status: 'live',
      score: { away: 14, home: 3 },
      segmentLabel: 'Q2 4:10',
      play: null,
    }
    await a.onGame(signal)
    expect(hark).toHaveLength(2)
    const status = await a.status()
    expect(status.message).toMatch(/Waiting for the iPhone/)
    expect(status.lastError?.message).toMatch(/accepted 0/)
    // Retried at its backoff, as a new request with the whole card.
    expect(ctx.alarmSets.at(-1)).toBe(NOW + 35_000)
    vi.setSystemTime(NOW + 35_000)
    await a.alarm()
    expect(hark).toHaveLength(3)
    expect(hark[2].body).toMatchObject({
      title: 'KC @ DEN',
      status: 'KC 14 – 3 DEN · Q2 4:10',
    })
  })

  it('rides out starts no iPhone takes without a start every minute (2026-12-19)', async () => {
    // Production that afternoon: every start answered accepted 0, and the
    // device-less card was terminal by its first update, so the engine
    // started again each minute, silently, for as long as the Game ran.
    vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
      hark.push({
        url,
        method: init.method!,
        body: JSON.parse(String(init.body)),
      })
      const start = init.method === 'POST' && url.endsWith('/live-activities')
      return Promise.resolve(
        start
          ? new Response(
              JSON.stringify({
                ok: true,
                activityId: `act_${hark.length}`,
                accepted: 0,
              }),
              { status: 201 },
            )
          : new Response(
              JSON.stringify({
                ok: false,
                error: 'Live Activity is already terminal',
              }),
              { status: 409 },
            ),
      )
    })
    const a = activity()
    await a.ensure('owner')
    // Half an hour of a live Game: a scoring signal every 10 seconds, and
    // the object's own alarm whenever it's due.
    for (let t = 0; t <= 30 * 60_000; t += 10_000) {
      vi.setSystemTime(NOW + t)
      const due = await ctx.storage.getAlarm()
      if (due !== null && due <= NOW + t) await a.alarm()
      await a.onGame({
        gameId: 'g1',
        status: 'live',
        score: { away: 7 + t / 10_000, home: 3 },
        segmentLabel: 'Q2 8:00',
        play: null,
      })
    }
    const starts = hark.filter(
      (c) => c.method === 'POST' && c.url.endsWith('/live-activities'),
    )
    // Backing off 1, 2, 4, then every 5 minutes: 9 starts, not 30.
    expect(starts.length).toBeLessThanOrEqual(9)
    expect(starts.length).toBeGreaterThanOrEqual(6)
    // Reported once, when the run crossed its threshold.
    expect(state.reported.filter((m) => /no iPhone took/.test(m))).toHaveLength(
      1,
    )
    expect((await a.status()).message).toMatch(/No iPhone took/)
  })

  it('starts at once when the owner changes a setting, despite a no-device backoff', async () => {
    const a = activity()
    await a.ensure('owner')
    await ctx.storage.put('state', {
      ...((await ctx.storage.get('state')) as object | undefined),
      noDevice: 4,
      startNotBefore: NOW + 5 * 60_000,
      lastStartAt: NOW - 2 * 60_000,
    })
    await a.configure('owner')
    await a.alarm()
    expect(hark.filter((c) => c.url.endsWith('/live-activities'))).toHaveLength(
      1,
    )
  })

  it('keeps a pinned Matchup up between its Starters’ Games', async () => {
    // KC's Game is over; BUF's is still to come. Nothing is live.
    sqlite.run("UPDATE games SET status='final', away_score=27, home_score=24")
    sqlite.run(
      "INSERT INTO teams (id,league,name,abbreviation) VALUES ('buf','nfl','Buffalo Bills','BUF'), ('mia','nfl','Miami Dolphins','MIA')",
    )
    sqlite.run(
      `INSERT INTO games (id,league,sports_day,starts_at,status,away_team_id,home_team_id,updated_at)
       VALUES ('g2','nfl','2026-12-06','2026-12-07T01:20:00Z','scheduled','buf','mia','x')`,
    )
    sqlite.run(
      "INSERT INTO sleeper_accounts (viewer_id,username,user_id,status,connected_at) VALUES ('owner','o','1','ok','x')",
    )
    const starter = (name: string, teamId: string, points: number) => ({
      espnId: name.length,
      name,
      slot: 'WR',
      slotId: 4,
      positionId: 3,
      starter: true,
      points,
      projected: 12,
      proTeamId: null,
      injury: null,
      breakdown: [],
      teamId,
    })
    const side = (name: string, score: number, lineup: Array<unknown>) => ({
      teamId: 1,
      name,
      abbrev: name.slice(0, 3),
      logo: null,
      record: null,
      score,
      projected: score + 10,
      lineup,
    })
    const matchup = {
      sport: 'football',
      leagueName: 'Flex Gods',
      scoringType: 'H2H_POINTS',
      matchupPeriod: 14,
      scoringPeriod: 14,
      mine: side('Mine', 83.3, [
        starter('Rashee Rice', 'kc', 18.2),
        starter('Khalil Shakir', 'buf', 0),
      ]),
      opponent: side('Theirs', 70.1, [starter('Tyreek Hill', 'mia', 0)]),
    }
    sqlite.run(
      `INSERT INTO fantasy_leagues (id,viewer_id,sport,provider,league_id,season,name,matchup,updated_at)
       VALUES ('lg1','owner','football','sleeper','L','2026','Flex Gods','${JSON.stringify(matchup)}','x')`,
    )
    sqlite.run(
      "UPDATE live_activity_settings SET mode='fantasy', pinned_league_row_id='lg1' WHERE viewer_id='owner'",
    )
    const a = activity()
    await a.ensure('owner')
    await a.alarm()
    expect(hark).toHaveLength(1)
    expect(hark[0].body).toMatchObject({
      title: 'Flex Gods',
      status: 'You 83.3 – 70.1 Opp',
      detail: '2 to go · proj 93.3–80.1',
    })
  })

  it('sends nothing for a Viewer who isn’t the owner', async () => {
    const a = activity()
    await a.ensure('friend')
    await a.alarm()
    expect(hark).toEqual([])
    expect((await a.status()).message).toBe('Not available')
    expect(await a.sendTest()).toMatchObject({ sent: false })
  })

  it('stays quiet when off', async () => {
    sqlite.run(
      "UPDATE live_activity_settings SET mode='off' WHERE viewer_id='owner'",
    )
    const a = activity()
    await a.ensure('owner')
    await a.alarm()
    expect(hark).toEqual([])
    expect((await a.status()).message).toBe('Off')
  })

  it('never logs the webhook', async () => {
    vi.stubGlobal('fetch', () =>
      Promise.reject(
        new Error(`getaddrinfo failed for ${HOOK}/live-activities`),
      ),
    )
    const a = activity()
    await a.ensure('owner')
    for (let i = 0; i < 4; i++) {
      vi.setSystemTime(NOW + i * 11 * 60_000)
      await a.alarm()
    }
    const status = await a.status()
    expect(status.lastError?.message).toContain('whk_[redacted]')
    expect(state.reported.length).toBeGreaterThan(0)
    const everything = [
      ...logs,
      ...state.reported,
      JSON.stringify(status),
      JSON.stringify([...ctx.data]),
    ]
    for (const line of everything) expect(line).not.toContain('SECRETtoken123')
  })
})
