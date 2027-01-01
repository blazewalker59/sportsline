/**
 * Who has a Player in each of the Viewer's own leagues: every league a team
 * has them in, never another account's, never a namesake's, and a league
 * that can't be checked said to be so. Bun only.
 */

import { beforeEach, describe, expect, it } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { Database } from '@/lib/db'
import type { LeagueRosters, RosterPlayer } from '@/lib/fantasy/whoHas'

const NOW = new Date('2026-12-31T12:00:00Z')
let db: Database

const on = (over: Partial<RosterPlayer>): RosterPlayer => ({
  espnId: 1,
  name: 'Nobody',
  injury: null,
  starter: false,
  owned: null,
  ...over,
})
const rosters = (
  teams: Record<number, Array<RosterPlayer>>,
  at = NOW.toISOString(),
): LeagueRosters => ({
  at,
  teams: Object.entries(teams).map(([id, players]) => ({
    teamId: Number(id),
    name: `Team ${id}`,
    abbrev: `T${id}`,
    players,
  })),
})

const read = async (playerId: string, viewerId = 'u1') => {
  const { readPlayerRosters } = await import('@/lib/fantasy/playerRosters')
  return readPlayerRosters(
    { db, viewer: { id: viewerId } as never },
    { playerId },
    NOW,
  )
}

describe.skipIf(!isBun)('who has a Player', () => {
  const league = async (over: Record<string, unknown>) => {
    const { fantasyLeagues } = await import('@/lib/db/schema')
    await db.insert(fantasyLeagues).values({
      viewerId: 'u1',
      sport: 'football',
      provider: 'espn',
      leagueId: String(over.id),
      season: 2026,
      teamId: 1,
      name: String(over.id),
      updatedAt: NOW.toISOString(),
      ...over,
      id: `${String(over.viewerId ?? 'u1')}~${String(over.id)}`,
    } as never)
  }

  beforeEach(async () => {
    const made = await sqliteDb()
    db = made.db as unknown as Database
    made.sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','A','a@example.com',1,0,0),('u2','B','b@example.com',1,0,0)",
    )
    const s = await import('@/lib/db/schema')
    await db.insert(s.teams).values([
      { id: 'tm_buf', league: 'nfl', name: 'Bills', abbreviation: 'BUF' },
      { id: 'tm_jax', league: 'nfl', name: 'Jaguars', abbreviation: 'JAX' },
      { id: 'tm_kc', league: 'mlb', name: 'Royals', abbreviation: 'KC' },
      { id: 'tm_lad', league: 'mlb', name: 'Dodgers', abbreviation: 'LAD' },
    ])
    await db.insert(s.players).values([
      { id: 'pl_qb', league: 'nfl', name: 'Josh Allen', teamId: 'tm_buf' },
      { id: 'pl_lb', league: 'nfl', name: 'Josh Allen', teamId: 'tm_jax' },
      { id: 'pl_p', league: 'mlb', name: 'Will Smith', teamId: 'tm_kc' },
      { id: 'pl_c', league: 'mlb', name: 'Will Smith', teamId: 'tm_lad' },
    ])
    await db.insert(s.sourceIds).values([
      { entity: 'player', source: 'espn', sourceId: '10', internalId: 'pl_qb' },
      { entity: 'player', source: 'espn', sourceId: '11', internalId: 'pl_lb' },
    ])
  })

  it('names every league a team has them in, across providers', async () => {
    await league({
      id: 'Work',
      position: 2,
      rosters: rosters({ 1: [on({ espnId: 10 })] }),
    })
    await league({
      id: 'Home',
      position: 1,
      rosters: rosters({ 1: [], 4: [on({ espnId: 10 })] }),
    })
    // Sleeper's own id, which is another Player's at ESPN.
    await league({
      id: 'Dynasty',
      position: 3,
      provider: 'sleeper',
      rosters: rosters({
        7: [on({ espnId: 11, name: 'Josh Allen', proTeamId: 2 })],
      }),
    })
    await league({
      id: 'Free there',
      position: 4,
      rosters: rosters({ 1: [on({})] }),
    })
    await league({
      id: 'Hidden',
      enabled: false,
      rosters: rosters({ 1: [on({ espnId: 10 })] }),
    })
    await league({
      id: 'Hoops',
      sport: 'basketball',
      rosters: rosters({ 1: [on({ espnId: 10 })] }),
    })
    const found = await read('pl_qb')
    expect(found.teams.map((t) => [t.league.name, t.team, t.mine])).toEqual([
      ['Home', 'Team 4', false],
      ['Work', 'Team 1', true],
      ['Dynasty', 'Team 7', false],
    ])
    expect(found.unread).toEqual([])
    // Only what the page shows of a league leaves the server.
    expect(Object.keys(found.teams[0].league).sort()).toEqual([
      'id',
      'name',
      'provider',
      'sport',
    ])
    // The namesake isn't on any of them, whatever his ESPN id matches.
    expect((await read('pl_lb')).teams).toEqual([])
  })

  it('never reads another account’s leagues', async () => {
    await league({
      id: 'Theirs',
      viewerId: 'u2',
      rosters: rosters({ 1: [on({ espnId: 10 })] }),
    })
    expect(await read('pl_qb')).toEqual({ teams: [], unread: [] })
    expect((await read('pl_qb', 'u2')).teams).toHaveLength(1)
  })

  it('tells namesakes apart by their real Team, or says it can’t', async () => {
    const smith = (proTeamId?: number) =>
      on({ espnId: 50, name: 'Will Smith', proTeamId })
    await league({
      id: 'Known',
      sport: 'baseball',
      rosters: rosters({ 3: [smith(19)] }),
    })
    // Kept before rosters carried the real Team.
    await league({
      id: 'Old',
      sport: 'baseball',
      rosters: rosters({ 3: [smith()] }),
    })
    const catcher = await read('pl_c')
    expect(catcher.teams.map((t) => t.league.name)).toEqual(['Known'])
    expect(catcher.unread).toEqual(['Old'])
    const pitcher = await read('pl_p')
    expect(pitcher.teams).toEqual([])
    expect(pitcher.unread).toEqual(['Old'])
  })

  it('says a league couldn’t be checked when its rosters are missing or old', async () => {
    await league({ id: 'Never read' })
    await league({
      id: 'Stopped',
      rosters: rosters({ 1: [on({ espnId: 10 })] }, '2026-12-20T12:00:00Z'),
    })
    expect(await read('pl_qb')).toEqual({
      teams: [],
      unread: ['Never read', 'Stopped'],
    })
  })

  it('answers nothing for a Player it doesn’t know', async () => {
    await league({ id: 'Home', rosters: rosters({ 1: [on({ espnId: 10 })] }) })
    expect(await read('pl_nope')).toEqual({ teams: [], unread: [] })
  })
})
