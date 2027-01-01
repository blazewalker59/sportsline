/**
 * Big night cards from finding to dismissing (docs/adr/0021), against
 * real queries; ESPN is a stand-in. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { asWritten } from '../../helpers/asWritten'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type * as FantasyClient from '@/lib/fantasy/client'
import type * as Vault from '@/lib/kalshi/vault'
import type { WireAvailable } from '@/lib/fantasy/freeAgents'
import type { ViewerContext } from '@/lib/viewer/context'

type Viewer = ViewerContext['viewer']

const state = vi.hoisted(() => ({
  db: null as unknown,
  /** ESPN's Players by league; an error in place of an answer. */
  players: {} as Record<string, Array<unknown> | Error>,
  asked: [] as Array<{ league: string; ids: Array<number> }>,
  reports: 0,
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: () => {
    state.reports++
    return Promise.resolve()
  },
}))
vi.mock('@/lib/kalshi/vault', async (original) => ({
  ...(await original<typeof Vault>()),
  unseal: (_key: string, sealed: { ciphertext: string }) =>
    Promise.resolve(sealed.ciphertext),
  isLegacy: () => false,
}))
vi.mock('@/lib/fantasy/client', async (original) => ({
  ...(await original<typeof FantasyClient>()),
  proSchedule: () => Promise.reject(new Error('no schedule')),
  playersNow: (
    _s: unknown,
    _sport: unknown,
    _y: unknown,
    league: string,
    ids: Array<number>,
  ) => {
    state.asked.push({ league, ids: [...ids] })
    const answer = state.players[league] ?? []
    return answer instanceof Error
      ? Promise.reject(answer)
      : Promise.resolve({
          players: (answer as Array<WireAvailable>).filter((p) =>
            ids.includes(p.id!),
          ),
          period: 70,
        })
  },
}))

const NOW = new Date('2026-12-29T03:00:00Z') // 10 PM Eastern on the 28th.
const later = (minutes: number) => new Date(NOW.getTime() + minutes * 60_000)

const BIG = ['31', '33', '5', '7', '12-20', '6-11', '3-4', '2', '0', '2', '+12']
const boxOf = (ids: Array<number>) =>
  JSON.stringify({
    tables: [
      {
        side: 'away',
        title: 'PHX',
        columns: [
          'MIN',
          'PTS',
          'REB',
          'AST',
          'FG',
          '3PT',
          'FT',
          'STL',
          'BLK',
          'TO',
          '+/-',
        ],
        rows: ids.map((n) => ({
          player: { id: `pl_${n}`, name: `P${n}` },
          note: null,
          sub: false,
          values: BIG,
        })),
      },
    ],
  })
const espn = (
  id: number,
  status = 'FREEAGENT',
  average = 24,
): WireAvailable => ({
  id,
  status,
  onTeamId: status === 'ONTEAM' ? 4 : 0,
  player: {
    id,
    fullName: `Player ${id}`,
    defaultPositionId: 1,
    proTeamId: 21,
    stats: [
      {
        statSourceId: 0,
        statSplitTypeId: 0,
        seasonId: 2027,
        scoringPeriodId: 0,
        appliedAverage: average,
        stats: { '42': 20 },
        averageStats: { '0': 12, '40': 30 },
      },
      {
        statSourceId: 0,
        statSplitTypeId: 5,
        seasonId: 2027,
        scoringPeriodId: 70,
        appliedTotal: 60,
      },
    ],
  },
})

describe.skipIf(!isBun)('Big nights', () => {
  let sqlite: {
    run: (sql: string, args?: Array<unknown>) => void
    query: (sql: string) => { all: () => Array<Record<string, unknown>> }
  }
  let db: Db.Database
  const env = {
    DB: {},
    ESPN_ENCRYPTION_KEY: 'key',
    BIG_NIGHT_SPORTS: 'basketball',
  } as Db.CloudflareEnv
  const viewer = { id: 'u1' } as Viewer
  const sync = async (now = NOW, e = env) =>
    (await import('@/lib/fantasy/bigNightSync')).syncBigNights(e, 'u1', now)
  const read = async (now = NOW, e = env, who = viewer) =>
    (await import('@/lib/fantasy/bigNightRead')).readBigNights(
      { db, env: e, viewer: who },
      now,
    )
  const dismiss = async (id: string, now = NOW, who = viewer) =>
    (await import('@/lib/fantasy/bigNightRead')).dismissBigNight(
      { db, viewer: who },
      id,
      now,
    )
  const setBox = (ids: Array<number>) =>
    sqlite.run('UPDATE games SET box = ?', [boxOf(ids)])

  beforeEach(async () => {
    const fresh = await sqliteDb()
    sqlite = fresh.sqlite as unknown as typeof sqlite
    db = fresh.db as unknown as Db.Database
    state.db = db
    state.asked = []
    state.reports = 0
    state.players = { '7': [espn(1)], '8': [espn(1)] }
    for (const u of ['u1', 'u2'])
      sqlite.run(
        `INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('${u}','V','${u}@example.com',1,0,0)`,
      )
    sqlite.run(
      "INSERT INTO espn_accounts (viewer_id,swid_ciphertext,swid_iv,s2_ciphertext,s2_iv,status,connected_at,moves_enabled) VALUES ('u1','ABCD','i','s2','i','ok','x',1)",
    )
    for (const [n, place] of [
      ['7', 0],
      ['8', 1],
    ] as const)
      sqlite.run(
        `INSERT INTO fantasy_leagues (id,viewer_id,sport,league_id,season,team_id,name,position,updated_at) VALUES ('u1~L${n}','u1','basketball','${n}',2027,3,'League ${n}',${place},'x')`,
      )
    for (const t of ['PHX', 'CHI'])
      sqlite.run(
        `INSERT INTO teams (id,league,abbreviation,name) VALUES ('tm_${t}','nba','${t}','${t}')`,
      )
    for (const n of [1, 2, 3, 4, 5]) {
      sqlite.run(
        `INSERT INTO players (id,league,name) VALUES ('pl_${n}','nba','Player ${n}')`,
      )
      sqlite.run(
        `INSERT INTO source_ids (entity,source,source_id,internal_id) VALUES ('player','espn-nba','${n}','pl_${n}')`,
      )
    }
    sqlite.run(
      "INSERT INTO games (id,league,sports_day,starts_at,status,away_team_id,home_team_id,away_score,home_score,box,updated_at) VALUES ('gm','nba','2026-12-28','2026-12-29T01:00:00Z','live','tm_PHX','tm_CHI',82,77,?,'2026-12-29T03:00:00.000Z')",
      [boxOf([1])],
    )
  })

  it('shows one card a Player, in the first league they’re available in', async () => {
    expect(await sync()).toBe(1)
    expect(await sync(later(1))).toBe(0)
    const cards = await read(later(1))
    expect(cards).toHaveLength(1)
    expect(cards[0]).toMatchObject({
      leagueId: 'u1~L7',
      leagueName: 'League 7',
      player: { espnId: 1, playerId: 'pl_1', waivers: false },
      game: { score: { away: 82, home: 77 } },
      figures: [
        { label: 'Points', value: '33' },
        {},
        { label: 'Fantasy', value: '60', normal: '24 avg' },
      ],
    })
    await asWritten(db)
    const [row] = sqlite.query('SELECT alert FROM fantasy_big_nights').all()
    expect(row.alert).toContain('Available in League 7.')
  })

  it('never shows a Player on a team, by the rosters kept or by ESPN', async () => {
    sqlite.run("UPDATE fantasy_leagues SET rosters = ? WHERE id = 'u1~L7'", [
      JSON.stringify({
        at: 'x',
        teams: [{ teamId: 4, players: [{ espnId: 1, starter: false }] }],
      }),
    ])
    state.players['8'] = [espn(1, 'ONTEAM')]
    expect(await sync()).toBe(0)
    // The first league already knew, so ESPN wasn't asked.
    expect(state.asked).toEqual([{ league: '8', ids: [1] }])
  })

  it('takes the card away once a team has them, and marks waivers', async () => {
    await sync()
    state.players['7'] = [espn(1, 'WAIVERS')]
    await sync(later(1))
    expect((await read(later(1)))[0].player.waivers).toBe(true)
    state.players = { '7': [espn(1, 'ONTEAM')], '8': [espn(1, 'ONTEAM')] }
    await sync(later(2))
    expect(await read(later(2))).toEqual([])
  })

  it('shows nothing ESPN hasn’t answered about lately', async () => {
    state.players = { '7': new Error('down'), '8': [] }
    expect(await sync()).toBe(0)
    expect(state.reports).toBe(1)
    state.players = { '7': [espn(1)] }
    await sync()
    state.players = { '7': new Error('down') }
    await sync(later(9))
    expect(await read(later(9))).toHaveLength(1)
    expect(await read(later(11))).toEqual([])
  })

  it('dismisses a Player in that league for a week, and only the Viewer’s own', async () => {
    await sync()
    const [{ id }] = await read()
    await expect(dismiss(id, NOW, { id: 'u2' } as Viewer)).rejects.toThrow(
      'No such card',
    )
    await dismiss(id)
    expect(await read()).toEqual([])
    // Not again that night, in any league.
    expect(await sync(later(1))).toBe(0)
    const next = async (day: string, at: string) => {
      sqlite.run(
        `UPDATE games SET id = 'gm${day}', sports_day = '${day}', updated_at = '${at}'`,
      )
      return sync(new Date(at))
    }
    // Two days on: the other league may, this one may not.
    await next('2026-12-30', '2026-12-31T03:00:00.000Z')
    await asWritten(db)
    expect(
      sqlite
        .query(
          "SELECT league_row_id AS l FROM fantasy_big_nights WHERE sports_day = '2026-12-30'",
        )
        .all(),
    ).toEqual([{ l: 'u1~L8' }])
    await next('2027-01-05', '2027-01-06T03:30:00.000Z')
    await asWritten(db)
    expect(
      sqlite
        .query(
          "SELECT league_row_id AS l FROM fantasy_big_nights WHERE sports_day = '2027-01-05'",
        )
        .all(),
    ).toEqual([{ l: 'u1~L7' }])
  })

  it('shows three a night at most', async () => {
    setBox([1, 2, 3, 4, 5])
    state.players = {
      '7': [1, 2, 3, 4, 5].map((n) => espn(n, 'FREEAGENT', 20 + n)),
    }
    expect(await sync()).toBe(3)
    expect((await read()).map((c) => c.player.espnId).sort()).toEqual([1, 2, 3])
    expect(await sync(later(1))).toBe(0)
  })

  it('stays until noon Eastern the next day', async () => {
    await sync()
    sqlite.run("UPDATE games SET status = 'final'")
    const at = async (iso: string) => {
      sqlite.run('UPDATE fantasy_big_nights SET checked_at = ?', [iso])
      return (await read(new Date(iso))).length
    }
    expect(await at('2026-12-29T16:59:00.000Z')).toBe(1)
    expect(await at('2026-12-29T17:01:00.000Z')).toBe(0)
  })

  it('has nothing with moves off, the sport off, or the Player asked for', async () => {
    expect(await sync(NOW, { ...env, BIG_NIGHT_SPORTS: 'football' })).toBe(0)
    await sync()
    expect(await read(NOW, { ...env, BIG_NIGHT_SPORTS: '' })).toEqual([])
    await asWritten(db)
    sqlite.run(
      `INSERT INTO fantasy_moves (id,viewer_id,league_row_id,kind,"add",status,created_at,updated_at) VALUES ('m','u1','u1~L7','add','{"espnId":1,"name":"P"}','pending','2026-12-29T03:05:00Z','x')`,
    )
    expect(await read()).toEqual([])
    sqlite.run('DELETE FROM fantasy_moves')
    expect(await read()).toHaveLength(1)
    sqlite.run('UPDATE espn_accounts SET moves_enabled = 0')
    expect(await read()).toEqual([])
    expect(await sync(later(1))).toBe(0)
  })
})
