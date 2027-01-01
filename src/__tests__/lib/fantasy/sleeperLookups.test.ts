/**
 * One Sleeper sync looks each missing player up once across its leagues:
 * every league picks its lookups as it would alone (the same cap), takes
 * any already found this sync, and asks again after a failure. Matchups
 * store exactly as before; nothing carries to the next sync. Sleeper is a
 * stand-in fetch; on the real migrations. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: (db: unknown) => db,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: () => Promise.resolve(),
  isAdmin: () => false,
}))

const API = 'https://api.sleeper.app/v1'
const APP = 'https://api.sleeper.com'
const ME = 'su1'

// Each league's rostered players the weekly feeds don't carry: L1 and L2
// share most (more than the 25-a-league cap), L3 its own. `flaky` fails
// its first lookup; Defenses (BUF) and empty slots ('0') are never looked up.
const range = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, i) => `m${from + i}`)
const MISSING: Record<string, Array<string>> = {
  L1: ['flaky', ...range(1, 30)],
  L2: [...range(5, 20), 'flaky', ...range(31, 34)],
  L3: [...range(40, 42), 'm1'],
}
const KNOWN = ['k1', 'k2', 'k3', 'k4']

function sleeperFetch(log: Array<string>) {
  let flakyAsked = 0
  const json = (body: unknown, status = 200) =>
    Promise.resolve(
      new Response(JSON.stringify(body), {
        status,
        headers: { 'content-type': 'application/json' },
      }),
    )
  return (input: string | URL | Request) => {
    const url = String(input instanceof Request ? input.url : input)
    log.push(url)
    if (url === `${API}/state/nfl`)
      return json({ week: 5, season: '2026', league_season: '2026' })
    if (url.startsWith(`${APP}/stats/nfl/2026/5`))
      return json(
        KNOWN.map((id) => ({
          player_id: id,
          team: 'KC',
          stats: { pts_ppr: 10 },
          player: { first_name: 'Known', last_name: id, position: 'WR' },
        })),
      )
    if (url.startsWith(`${APP}/projections/nfl/2026/5`))
      return json(
        KNOWN.map((id) => ({ player_id: id, stats: { pts_ppr: 12 } })),
      )
    const player = /\/players\/nfl\/([^/?]+)$/.exec(url)
    if (player) {
      const id = decodeURIComponent(player[1])
      if (id === 'flaky' && flakyAsked++ === 0) return json(null, 404)
      return json({
        first_name: 'Looked',
        last_name: id,
        position: 'RB',
        team: 'DAL',
      })
    }
    const league = /\/league\/(L\d)(\/.*)?$/.exec(url)
    if (league) {
      const [, id, rest = ''] = league
      const mine = [...MISSING[id], 'k1', 'k2', 'BUF', '0']
      if (rest === '')
        return json({
          league_id: id,
          name: `League ${id}`,
          season: '2026',
          roster_positions: ['QB', 'RB', 'WR', 'TE', 'FLEX', 'K', 'DEF'],
          scoring_settings: { rec: 1 },
        })
      if (rest === '/rosters')
        return json([
          {
            roster_id: 1,
            owner_id: ME,
            players: mine,
            starters: mine.slice(0, 7),
          },
          {
            roster_id: 2,
            owner_id: 'other',
            players: ['k3', 'k4'],
            starters: ['k3', 'k4'],
          },
        ])
      if (rest === '/users')
        return json([
          { user_id: ME, display_name: 'Me' },
          { user_id: 'other', display_name: 'Them' },
        ])
      if (rest === '/matchups/5')
        return json([
          {
            roster_id: 1,
            matchup_id: 1,
            points: 50,
            starters: mine.slice(0, 7),
            players: mine,
            players_points: {},
          },
          {
            roster_id: 2,
            matchup_id: 1,
            points: 40,
            starters: ['k3', 'k4'],
            players: ['k3', 'k4'],
            players_points: {},
          },
        ])
    }
    return json({ error: `unexpected ${url}` }, 404)
  }
}

describe.skipIf(!isBun)('Sleeper player lookups across one sync', () => {
  let made: Awaited<ReturnType<typeof sqliteDb>>
  const log: Array<string> = []
  const lookups = () =>
    log.flatMap((u) => {
      const m = /\/players\/nfl\/([^/?]+)$/.exec(u)
      return m ? [decodeURIComponent(m[1])] : []
    })

  beforeEach(async () => {
    log.length = 0
    made = await sqliteDb()
    const run = (sql: string) => made.sqlite.run(sql)
    run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0)",
    )
    run(
      `INSERT INTO sleeper_accounts (viewer_id, username, user_id, status, connected_at, discovered_at) VALUES ('u1','fan','${ME}','ok','2026-10-01','${new Date().toISOString()}')`,
    )
    for (const id of ['L1', 'L2', 'L3'])
      run(
        `INSERT INTO fantasy_leagues (id,viewer_id,sport,provider,league_id,season,name,enabled,updated_at) VALUES ('u1~sleeper~${id}','u1','football','sleeper','${id}',2026,'League ${id}',1,'x')`,
      )
    vi.stubGlobal('fetch', sleeperFetch(log))
  })

  const sync = async () => {
    const { syncAccount } = await import('@/lib/fantasy/sleeper/sync')
    return syncAccount({ DB: made.db } as never, 'u1')
  }
  it('looks each player up once a sync, within each league’s cap', async () => {
    expect(await sync()).toBe(3)
    const asked = lookups()
    // Each league's own first 25, as alone; one request per player found,
    // `flaky` twice (it failed the first time), the overlap reused.
    const selected = Object.values(MISSING).map((ids) => ids.slice(0, 25))
    const union = new Set(selected.flat())
    expect(asked.filter((id) => id !== 'flaky').sort()).toEqual(
      [...union].filter((id) => id !== 'flaky').sort(),
    )
    expect(asked.filter((id) => id === 'flaky')).toHaveLength(2)
    // Before: every league asked for each of its own 25.
    expect(selected.flat()).toHaveLength(25 + 21 + 4)
    expect(asked).toHaveLength(union.size + 1)
    expect(asked.some((id) => /^(BUF|0|k\d)$/.test(id))).toBe(false)

    // Each league's Lineup names the players it looked up (or reused).
    const { fantasyLeagues } = await import('@/lib/db/schema')
    const { sealer } = await import('@/lib/sealed/keys')
    const db = made.db as unknown as Db.Database
    const s = await sealer(db, 'u1')
    const rows = s.opened(
      fantasyLeagues,
      await db.select().from(fantasyLeagues),
    )
    const names = (leagueId: string) =>
      rows
        .find((r) => r.leagueId === leagueId)!
        .matchup!.mine.lineup.map((p) => p.name)
    expect(names('L2')).toContain('Looked m5')
    expect(names('L2')).toContain('Looked flaky')
    expect(names('L3')).toContain('Looked m1')
    // L1 asked for `flaky` first and was refused: it stays unnamed there.
    expect(names('L1')).not.toContain('Looked flaky')
  })

  it('keeps nothing from one sync for the next', async () => {
    await sync()
    const first = lookups().length
    log.length = 0
    await sync()
    expect(lookups().length).toBe(first - 1) // `flaky` answers first time now
  })
})
