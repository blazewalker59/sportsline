/**
 * Lineup guard end to end on the real migrations (docs/adr/0019): a sync
 * finds a Starter who's out, and the Viewer's devices are told once. ESPN,
 * Apple and Web Push are stand-ins; nothing reaches the network. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'
import type * as FantasyClient from '@/lib/fantasy/client'
import type * as Vault from '@/lib/kalshi/vault'
import type { ViewerContext } from '@/lib/viewer/context'
import type { WireLeague } from '@/lib/fantasy/matchup'
import { fantasyLeagueViewSchema } from '@/lib/api/schemas'

const NOW = Date.parse('2027-01-08T23:49:00Z')
const T730 = Date.parse('2027-01-09T00:30:00Z')
const T800 = Date.parse('2027-01-09T01:00:00Z')

const state = vi.hoisted(() => ({
  db: null as unknown,
  /** ESPN id → slot. */
  slots: {} as Record<number, number>,
  status: {} as Record<number, string>,
  locked: [] as Array<number>,
  scoringType: 'H2H_POINTS',
  espnDown: false,
  scheduleDown: false,
  schedules: 0,
  sent: [] as Array<{ endpoint: string; payload: string; ttl?: number }>,
  result: 'sent' as 'sent' | 'failed',
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/ops/errors', () => ({ reportError: () => Promise.resolve() }))
vi.mock('@/lib/kalshi/vault', async (original) => ({
  ...(await original<typeof Vault>()),
  unseal: (_key: string, sealed: { ciphertext: string }) =>
    Promise.resolve(sealed.ciphertext),
  isLegacy: () => false,
}))
vi.mock('@/lib/push/webpush', () => ({
  sendPush: (
    device: { endpoint: string },
    payload: string,
    _keys: unknown,
    options?: { ttlSeconds?: number },
  ) => {
    state.sent.push({
      endpoint: device.endpoint,
      payload,
      ttl: options?.ttlSeconds,
    })
    return Promise.resolve(state.result)
  },
}))

// SG 1, UTIL 11, Bench 12. Booker (1) starts; Maxey (2) sits.
const MEN: Record<number, { name: string; pro: number; slots: Array<number> }> =
  {
    1: { name: 'Devin Booker', pro: 1, slots: [1, 11, 12, 13] },
    2: { name: 'Tyrese Maxey', pro: 2, slots: [1, 11, 12, 13] },
    3: { name: 'Jalen Brunson', pro: 2, slots: [11, 12, 13] },
  }
const league = (): WireLeague =>
  structuredClone({
    scoringPeriodId: 81,
    status: {
      currentMatchupPeriod: 12,
      latestScoringPeriod: 81,
      transactionScoringPeriod: 81,
      finalScoringPeriod: 167,
    },
    settings: {
      name: 'Hardwood Heroes',
      scoringSettings: { scoringType: state.scoringType },
      rosterSettings: {
        lineupSlotCounts: { 1: 1, 11: 1, 12: 1 },
        lineupLocktimeType: 'INDIVIDUAL_GAME',
      },
    },
    schedule: [
      { matchupPeriodId: 12, home: { teamId: 3 }, away: { teamId: 4 } },
    ],
    teams: [
      { id: 4, name: 'Them', owners: ['{OTHER}'], roster: { entries: [] } },
      {
        id: 3,
        name: 'Us',
        owners: ['{ABCD}'],
        roster: {
          entries: Object.entries(state.slots).map(([id, slot]) => ({
            lineupSlotId: slot,
            playerId: Number(id),
            playerPoolEntry: {
              lineupLocked: state.locked.includes(Number(id)),
              player: {
                id: Number(id),
                fullName: MEN[Number(id)].name,
                proTeamId: MEN[Number(id)].pro,
                eligibleSlots: MEN[Number(id)].slots,
                injuryStatus: state.status[Number(id)] ?? 'ACTIVE',
                stats: [{ id: '002027', statSourceId: 0, appliedAverage: 30 }],
              },
            },
          })),
        },
      },
    ],
  }) as unknown as WireLeague

vi.mock('@/lib/fantasy/client', async (original) => {
  const mod = await original<typeof FantasyClient>()
  return {
    ...mod,
    leagueViews: () =>
      state.espnDown
        ? Promise.reject(new mod.EspnError(503, 'ESPN 503'))
        : Promise.resolve(league()),
    leagueActivity: () => Promise.resolve([]),
    playerCards: () => Promise.resolve([]),
    playerPool: () => Promise.resolve([]),
    waiverClaims: () => Promise.resolve([]),
    leagueRosters: () => Promise.resolve(league()),
    proSchedule: () => {
      state.schedules++
      if (state.scheduleDown) return Promise.reject(new Error('ESPN 500'))
      const game = (date: number, homeProTeamId: number) => ({
        proGamesByScoringPeriod: {
          '81': [{ date, homeProTeamId, awayProTeamId: 9 }],
        },
      })
      return Promise.resolve({
        settings: {
          proTeams: [
            { id: 1, abbrev: 'PHX', ...game(T800, 1) },
            { id: 2, abbrev: 'PHI', ...game(T730, 2) },
            { id: 9, abbrev: 'NIN' },
          ],
        },
      })
    },
  }
})

describe.skipIf(!isBun)('Lineup guard', () => {
  type Sqlite = Awaited<ReturnType<typeof sqliteDb>>['sqlite']
  let sqlite: Sqlite
  const env = {
    DB: {},
    ESPN_ENCRYPTION_KEY: 'k',
    VAPID_PUBLIC_KEY: 'pub',
    VAPID_PRIVATE_JWK: '{}',
  } as unknown as CloudflareEnv

  const kept = () => sqlite.query('SELECT * FROM lineup_guards').all()
  /** One pass of the Viewer's sync, as ViewerSync runs it. */
  const pass = async (at = NOW) => {
    vi.setSystemTime(at)
    const { syncAccount } = await import('@/lib/fantasy/sync')
    const { sendLineupAlerts } = await import('@/lib/push/lineupAlerts')
    const since = Date.now()
    await syncAccount(env, 'u1').catch(() => 0)
    const before = state.sent.length
    await sendLineupAlerts(env, 'u1', 'espn', since)
    return state.sent.slice(before).map((s) => {
      const m = JSON.parse(s.payload) as {
        title: string
        body: string
        quiet?: boolean
      }
      return [m.title, m.body, ...(m.quiet ? ['quiet'] : [])]
    })
  }
  const ctx = () =>
    ({ db: state.db, viewer: { id: 'u1' } }) as unknown as ViewerContext
  const view = async () => {
    const { readFantasyLeagues } = await import('@/lib/fantasy/read')
    return fantasyLeagueViewSchema.parse((await readFantasyLeagues(ctx()))[0])
  }
  const BOOKER = ['FANTASY · Booker is out', 'Maxey can start. Locks 7:30 PM.']

  beforeEach(async () => {
    vi.useFakeTimers({ toFake: ['Date'], now: NOW })
    vi.stubGlobal('fetch', () =>
      Promise.reject(new Error('unexpected network fetch')),
    )
    vi.spyOn(console, 'error').mockImplementation((...args) => {
      throw new Error(args.join(' '))
    })
    Object.assign(state, {
      slots: { 1: 1, 3: 11, 2: 12 },
      status: { 1: 'OUT' },
      locked: [],
      scoringType: 'H2H_POINTS',
      espnDown: false,
      scheduleDown: false,
      schedules: 0,
      sent: [],
      result: 'sent',
    })
    const made = await sqliteDb()
    state.db = made.db
    sqlite = made.sqlite
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO espn_accounts (viewer_id,swid_ciphertext,swid_iv,s2_ciphertext,s2_iv,status,connected_at,discovered_at,moves_enabled) VALUES ('u1','ABCD','i','s2','i','ok','2026-10-01T00:00:00Z','2027-01-08T23:00:00Z',1)",
    )
    sqlite.run(
      "INSERT INTO fantasy_leagues (id,viewer_id,sport,league_id,season,team_id,name,updated_at) VALUES ('u1~basketball~7','u1','basketball','7',2027,3,'Hardwood Heroes','x')",
    )
    sqlite.run("INSERT INTO lineup_alert_switch (viewer_id) VALUES ('*')")
    sqlite.run(
      "INSERT INTO push_subscriptions (endpoint, viewer_id, p256dh, auth, created_at, time_zone) VALUES ('https://push/1','u1','k','a','','America/New_York')",
    )
  })
  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  it('tells of a Starter who’s out, once, and shows it in the league', async () => {
    expect(await pass()).toEqual([BOOKER])
    expect(state.sent[0].ttl).toBe(41 * 60)
    expect((await view()).guard).toMatchObject({
      period: 81,
      locksAt: '2027-01-09T00:30:00.000Z',
      out: [{ name: 'Devin Booker', in: { name: 'Tyrese Maxey' } }],
    })
    expect(await pass(NOW + 120_000)).toEqual([])
  })

  it('asks for nothing and keeps nothing when no one is out', async () => {
    state.status = { 1: 'QUESTIONABLE', 2: 'OUT' }
    expect(await pass()).toEqual([])
    expect(state.schedules).toBe(0)
    expect(kept()).toEqual([])
    expect((await view()).guard).toBeUndefined()
  })

  it('says nothing from data it couldn’t read, or that’s old', async () => {
    state.scheduleDown = true
    expect(await pass()).toEqual([])
    expect(kept()).toEqual([])
    state.scheduleDown = false
    vi.setSystemTime(NOW)
    const { syncAccount } = await import('@/lib/fantasy/sync')
    await syncAccount(env, 'u1')
    expect(kept()).toHaveLength(1)
    // ESPN goes down: what was read before isn't told as if it were now.
    state.espnDown = true
    expect(await pass(NOW + 120_000)).toEqual([])
    vi.setSystemTime(NOW + 11 * 60_000)
    expect((await view()).guard).toBeUndefined()
  })

  it('puts it right without a sound once he’s cleared', async () => {
    await pass()
    state.status = {}
    expect(await pass(NOW + 120_000)).toEqual([
      ['FANTASY · Booker is no longer out', '', 'quiet'],
    ])
    expect(await pass(NOW + 240_000)).toEqual([])
    expect((await view()).guard).toBeUndefined()
  })

  it('puts it right when they’ve been swapped on ESPN', async () => {
    await pass()
    state.slots = { 2: 1, 3: 11, 1: 12 }
    expect(await pass(NOW + 120_000)).toEqual([
      ['FANTASY · Booker isn’t starting', '', 'quiet'],
    ])
  })

  it('says nothing after the lock', async () => {
    state.locked = [1]
    expect(await pass()).toEqual([])
    state.locked = []
    state.slots = { 1: 1, 3: 11 }
    // No one to bring in, and an add would land tomorrow.
    expect(await pass(T730 + 1000)).toEqual([])
  })

  it('leaves out a Game our own Source says is postponed', async () => {
    sqlite.run(
      "INSERT INTO teams (id,league,name,abbreviation) VALUES ('tm_phx','nba','Suns','PHX'),('tm_x','nba','Others','X')",
    )
    sqlite.run(
      "INSERT INTO source_ids (entity,source,source_id,internal_id) VALUES ('team','espn','1','tm_phx')",
    )
    sqlite.run(
      "INSERT INTO games (id,league,sports_day,starts_at,status,away_team_id,home_team_id,updated_at) VALUES ('g1','nba','2027-01-08','2027-01-09T01:00:00.000Z','postponed','tm_x','tm_phx','x')",
    )
    const { dropPostponed } = await import('@/lib/fantasy/guardRead')
    const game = { startsAt: T800, opponent: 'NIN', home: true, tbd: false }
    const lineup = {
      rows: [
        { player: { teamId: 'tm_phx', games: [game] } },
        { player: { teamId: 'tm_other', games: [game] } },
      ],
    } as unknown as Parameters<typeof dropPostponed>[2]
    await dropPostponed(state.db as Db.Database, 'basketball', lineup)
    expect(lineup.rows.map((r) => r.player!.games!.length)).toEqual([0, 1])
  })

  it('waits while they’re setting it here, and after', async () => {
    const change = (status: string, updated: number) =>
      sqlite.run(
        `INSERT INTO lineup_changes (id,viewer_id,league_row_id,period,lands_on,moves,request,status,created_at,updated_at) SELECT '${status}','u1',id,'{}','{}','[]','','${status}','${new Date(updated).toISOString()}','${new Date(updated).toISOString()}' FROM fantasy_leagues`,
      )
    change('sending', NOW - 1000)
    expect(await pass()).toEqual([])
    sqlite.run('DELETE FROM lineup_changes')
    // Stuck for good isn't waited on.
    change('unknown', NOW - 20 * 60_000)
    expect(await pass()).toEqual([BOOKER])
  })

  it('stays quiet for leagues Quick lineup isn’t for', async () => {
    state.scoringType = 'TOTAL_SEASON_POINTS'
    expect(await pass()).toEqual([])
    expect(state.schedules).toBe(0)
  })

  it('tells them with roster moves off too', async () => {
    sqlite.run('UPDATE espn_accounts SET moves_enabled = 0')
    expect(await pass()).toEqual([BOOKER])
  })

  it('sends none while they’re switched off, and shows it still', async () => {
    sqlite.run('DELETE FROM lineup_alert_switch')
    expect(await pass()).toEqual([])
    expect((await view()).guard).toBeDefined()
    // On for them alone.
    sqlite.run("INSERT INTO lineup_alert_switch (viewer_id) VALUES ('u1')")
    expect(await pass(NOW + 120_000)).toEqual([BOOKER])
  })

  it('sends none with Fantasy’s Alerts off, and tries again if none went', async () => {
    state.result = 'failed'
    expect(await pass()).toEqual([BOOKER])
    state.result = 'sent'
    expect(await pass(NOW + 120_000)).toEqual([BOOKER])
    sqlite.run('UPDATE lineup_guards SET told = NULL')
    const { saveAlertLevels, readAlertLevels } =
      await import('@/lib/push/levels')
    await saveAlertLevels(ctx(), {
      ...(await readAlertLevels(ctx())),
      fantasy: 'off',
    })
    expect(await pass(NOW + 240_000)).toEqual([])
  })

  it('names the league when there are several', async () => {
    sqlite.run(
      "INSERT INTO fantasy_leagues (id,viewer_id,sport,provider,league_id,season,name,updated_at) VALUES ('u1~football~8','u1','football','sleeper','8',2026,'Dynasty','x')",
    )
    expect(await pass()).toEqual([
      [BOOKER[0], `Hardwood Heroes · ${BOOKER[1]}`],
    ])
  })
})
