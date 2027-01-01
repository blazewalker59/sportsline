/**
 * Summary reads select only what a summary shows: the day's Games,
 * catch-up's Games, a Matchup's schedule and the Sharp loader leave a
 * Game's box score in D1, and the connection readers leave the sealed
 * credentials there. The answers match the old whole-row reads (kept
 * verbatim below) exactly, in the same number of queries. Bun only.
 */

import { beforeAll, describe, expect, it, vi } from 'vitest'
import { aliasedTable, eq, inArray } from 'drizzle-orm'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { Database } from '@/lib/db'
import type { GameSummary } from '@/lib/model/timeline'
import {
  espnAccounts,
  games,
  kalshiAccounts,
  sleeperAccounts,
  teams,
} from '@/lib/db/schema'
import { toGameSummary } from '@/lib/live/rows'
import { compareStarts } from '@/lib/time/instant'

const DAY = '2026-10-17'
const viewer = (id: string) => ({
  id,
  name: 'V',
  email: 'v@example.com',
  image: null,
})

// ─── The reads as they were, whole rows (verbatim but for names) ─────────
async function oldDayGames(db: Database, sportsDay: string) {
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const rows = await db
    .select({ game: games, away, home })
    .from(games)
    .innerJoin(away, eq(away.id, games.awayTeamId))
    .innerJoin(home, eq(home.id, games.homeTeamId))
    .where(eq(games.sportsDay, sportsDay))
    .orderBy(games.startsAt, games.id)
  return rows
    .map((r) => toGameSummary(r.game, r.away, r.home))
    .sort((a, b) => compareStarts(a.startsAt, b.startsAt))
}
async function oldGameSummaries(db: Database, ids: Array<string>) {
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const rows = await db
    .select({ game: games, away, home })
    .from(games)
    .innerJoin(away, eq(away.id, games.awayTeamId))
    .innerJoin(home, eq(home.id, games.homeTeamId))
    .where(inArray(games.id, ids))
  return rows.map((r) => toGameSummary(r.game, r.away, r.home))
}
async function oldConnections(db: Database, viewerId: string) {
  const espn = await db
    .select()
    .from(espnAccounts)
    .where(eq(espnAccounts.viewerId, viewerId))
    .get()
  const sleeper = await db
    .select()
    .from(sleeperAccounts)
    .where(eq(sleeperAccounts.viewerId, viewerId))
    .get()
  const kalshi = await db
    .select()
    .from(kalshiAccounts)
    .where(eq(kalshiAccounts.viewerId, viewerId))
    .get()
  return {
    espn: espn
      ? {
          status: espn.status,
          lastError: espn.lastError,
          syncedAt: espn.syncedAt,
          movesEnabled: espn.movesEnabled,
          profile: espn.found?.profile ?? null,
        }
      : null,
    sleeper: sleeper
      ? {
          username: sleeper.username,
          status: sleeper.status,
          lastError: sleeper.lastError,
          syncedAt: sleeper.syncedAt,
        }
      : null,
    kalshi: kalshi
      ? {
          keyId: kalshi.keyId,
          status: kalshi.status,
          lastError: kalshi.lastError,
          syncedAt: kalshi.syncedAt,
          changeDisplay: kalshi.changeDisplay,
        }
      : null,
  }
}

describe.skipIf(!isBun)('summary reads', () => {
  let db: Database
  let sqlite: { prepare: (sql: string) => unknown }
  const BIG_BOX = {
    league: 'nba',
    teams: Array.from({ length: 2 }, (_team, t) => ({
      side: t ? 'home' : 'away',
      players: Array.from({ length: 15 }, (_, i) => ({
        id: `pl_${t}_${i}`,
        name: `Player ${i}`,
        stats: { pts: i, reb: i, ast: i, min: '30:00' },
      })),
    })),
  }

  beforeAll(async () => {
    const made = await sqliteDb()
    db = made.db as unknown as Database
    sqlite = made.sqlite as never
    const run = (sql: string) => made.sqlite.run(sql)
    run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','A','a@example.com',1,0,0),('u2','B','b@example.com',1,0,0),('u3','C','c@example.com',1,0,0)",
    )
    run(`INSERT INTO teams (id, league, name, abbreviation, logo_url) VALUES
      ('tm_a','nba','Knicks','NYK','https://x/a.png'),('tm_b','nba','Celtics','BOS',NULL),
      ('tm_bama','cfb','Alabama','BAMA',NULL),('tm_uga','cfb','Georgia','UGA',NULL),
      ('tm_c','nfl','Browns','CLE',NULL),('tm_d','nfl','Steelers','PIT',NULL)`)
    const box = JSON.stringify(BIG_BOX).replace(/'/g, "''")
    const situation = JSON.stringify({
      segment: 4,
      clock: '1:02',
      detail: { possession: 'home', onCourt: ['pl_1'] },
    })
    // Large and missing boxes, delayed and final, college ranks and
    // Conferences, a start stored in an older form, and two tied starts.
    run(`INSERT INTO games (id, league, sports_day, starts_at, status, away_team_id, home_team_id, away_score, home_score, away_rank, home_rank, away_conference, home_conference, situation, box, updated_at) VALUES
      ('gm_live','nba','${DAY}','${DAY}T23:00:00Z','live','tm_a','tm_b',88,90,NULL,NULL,NULL,NULL,'${situation}','${box}',''),
      ('gm_tie','nba','${DAY}','${DAY}T23:00:00Z','delayed','tm_b','tm_a',0,0,NULL,NULL,NULL,NULL,NULL,NULL,''),
      ('gm_cfb','cfb','${DAY}','${DAY}T19:30:00.000Z','final','tm_bama','tm_uga',24,21,3,1,'sec','sec',NULL,'${box}',''),
      ('gm_old','nfl','${DAY}','2026-10-17T13:00:00-04:00','scheduled','tm_c','tm_d',0,0,NULL,NULL,NULL,NULL,NULL,'null',''),
      ('gm_other','nfl','2026-10-18','2026-10-18T17:00:00Z','final','tm_c','tm_d',10,7,NULL,NULL,NULL,NULL,NULL,'${box}','')`)
    run(`INSERT INTO espn_accounts (viewer_id, swid_ciphertext, swid_iv, s2_ciphertext, s2_iv, status, last_error, connected_at, synced_at, moves_enabled) VALUES
      ('u1','SECRET','IV','SECRET','IV','ok',NULL,'${DAY}','${DAY}T12:00:00Z',1),
      ('u2','SECRET','IV','SECRET','IV','error','Sign in again','${DAY}',NULL,0)`)
    run(`INSERT INTO sleeper_accounts (viewer_id, username, user_id, status, last_error, connected_at, synced_at) VALUES
      ('u1','fan','123','ok',NULL,'${DAY}','${DAY}T12:00:00Z')`)
    run(`INSERT INTO kalshi_accounts (viewer_id, key_id, key_type, key_ciphertext, key_iv, scopes, status, last_error, connected_at, synced_at, change_display) VALUES
      ('u1','key-1','rsa','SECRET','IV','["read"]','ok',NULL,'${DAY}','${DAY}T12:00:00Z','percent'),
      ('u2','key-2','ed25519','SECRET','IV','["read"]','error','Key revoked','${DAY}',NULL,'dollars')`)
  })

  /** Every SQL statement prepared while `read` runs. */
  async function statements(read: () => Promise<unknown>) {
    const seen: Array<string> = []
    const prepare = sqlite.prepare.bind(sqlite)
    const spy = vi.spyOn(sqlite, 'prepare').mockImplementation(((
      sql: string,
    ) => {
      seen.push(sql)
      return prepare(sql)
    }) as never)
    try {
      const result = await read()
      return { seen, result }
    } finally {
      spy.mockRestore()
    }
  }

  it('reads a day’s Games as before, without their box scores', async () => {
    const { readDayGames } = await import('@/lib/timeline/read')
    for (const sportsDay of [DAY, '2026-10-18', '2026-10-19']) {
      const before = await statements(() => oldDayGames(db, sportsDay))
      const after = await statements(() => readDayGames({ db }, { sportsDay }))
      expect(after.result, sportsDay).toEqual(before.result)
      expect(JSON.stringify(after.result)).toBe(JSON.stringify(before.result))
      expect(after.seen).toHaveLength(before.seen.length)
      expect(before.seen.join()).toMatch(/"box"/)
      expect(after.seen.join()).not.toMatch(/"box"/)
    }
    // The fixtures exercise what a summary carries.
    const day = (await readDayGames({ db }, { sportsDay: DAY })) as Array<
      GameSummary & { situation: unknown }
    >
    expect(day.map((g) => g.id)).toEqual([
      'gm_old',
      'gm_cfb',
      'gm_live',
      'gm_tie',
    ])
    expect(day[1].awayTeam).toMatchObject({ rank: 3, conference: 'sec' })
    expect(day[2].situation).not.toBeNull()
  })

  it('reads Games by id (catch-up, reconnect) as before, without boxes', async () => {
    const { readGameSummaries } = await import('@/lib/timeline/read')
    const ids = ['gm_live', 'gm_cfb', 'gm_old', 'gm_other', 'gm_missing']
    const before = await statements(() => oldGameSummaries(db, ids))
    const after = await statements(() => readGameSummaries(db, ids))
    expect(after.result).toEqual(before.result)
    expect(after.seen).toHaveLength(before.seen.length)
    expect(after.seen.join()).not.toMatch(/"box"/)
    expect(await readGameSummaries(db, [])).toEqual([])
  })

  it('reads a Matchup’s stored Games without boxes', async () => {
    const { storedMatchupGames } = await import('@/lib/fantasy/schedule')
    const after = await statements(() =>
      storedMatchupGames(
        db,
        'nba',
        { from: DAY, through: '2026-10-19' },
        ['tm_a'],
        ['BOS'],
      ),
    )
    const rows = after.result as Awaited<ReturnType<typeof storedMatchupGames>>
    expect(after.seen.join()).not.toMatch(/"box"/)
    const old = await oldGameSummaries(db, ['gm_live', 'gm_tie'])
    const byId = new Map(old.map((g) => [g.id, g]))
    expect(rows).toHaveLength(4)
    for (const r of rows)
      expect(toGameSummary(r.game, r.away, r.home)).toEqual(byId.get(r.game.id))
  })

  it('loads the Sharp window’s Games with the same fields, no box', async () => {
    const { loadGames } = await import('@/lib/sharp/sources')
    const after = await statements(() =>
      loadGames(db, DAY, '2026-10-18', ['nba', 'nfl']),
    )
    expect(after.seen.join()).not.toMatch(/"box"/)
    const refs = after.result as Awaited<ReturnType<typeof loadGames>>
    expect(refs.map((r) => r.gameId).sort()).toEqual([
      'gm_live',
      'gm_old',
      'gm_other',
      'gm_tie',
    ])
    expect(refs.find((r) => r.gameId === 'gm_old')).toEqual({
      gameId: 'gm_old',
      league: 'nfl',
      startsAt: '2026-10-17T13:00:00-04:00',
      status: 'scheduled',
      away: {
        id: 'tm_c',
        league: 'nfl',
        name: 'Browns',
        abbreviation: 'CLE',
        logoUrl: null,
      },
      home: {
        id: 'tm_d',
        league: 'nfl',
        name: 'Steelers',
        abbreviation: 'PIT',
        logoUrl: null,
      },
    })
  })

  // Counts statements: sealing each test's rows first is many.
  it.skipIf(process.env.SEALED_ROWS).each(['u1', 'u2', 'u3'])(
    'reads %s’s connections as before, leaving sealed keys unread',
    async (id) => {
      const fantasy = await import('@/lib/fantasy/read')
      const kalshi = await import('@/lib/kalshi/read')
      const reader = { db, viewer: viewer(id) }
      const after = await statements(async () => ({
        espn: await fantasy.readEspnConnection(reader),
        sleeper: await fantasy.readSleeperConnection(reader),
        kalshi: await kalshi.readKalshiConnection(reader),
      }))
      expect(after.result).toEqual(await oldConnections(db, id))
      expect(after.seen).toHaveLength(3)
      expect(after.seen.join()).not.toMatch(/ciphertext|_iv"|"user_id"/)
    },
  )
})
