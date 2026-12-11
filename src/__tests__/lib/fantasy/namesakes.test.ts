/**
 * Fantasy Players matched by name (baseball has no ESPN ids of ours): a
 * name two of our Players share goes to the one on the Player's pro team,
 * and to neither when nothing tells them apart. Bun only.
 */

import { beforeEach, describe, expect, it } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { Database } from '@/lib/db'

let db: Database

const lineupPlayer = (proTeamId: number | null) => ({
  espnId: 1,
  name: 'Will Smith',
  proTeamId,
  playerId: null as string | null,
  headshot: null,
  teamId: null,
  teamLogo: null,
  teamAbbrev: null,
})

describe.skipIf(!isBun)('Fantasy Players who share a name', () => {
  beforeEach(async () => {
    db = (await sqliteDb()).db as unknown as Database
    const s = await import('@/lib/db/schema')
    await db.insert(s.teams).values([
      {
        id: 'tm_kc',
        league: 'mlb',
        name: 'Kansas City Royals',
        abbreviation: 'KC',
      },
      {
        id: 'tm_lad',
        league: 'mlb',
        name: 'Los Angeles Dodgers',
        abbreviation: 'LAD',
      },
    ])
    await db.insert(s.players).values([
      { id: 'pl_pitcher', league: 'mlb', name: 'Will Smith', teamId: 'tm_kc' },
      { id: 'pl_catcher', league: 'mlb', name: 'Will Smith', teamId: 'tm_lad' },
    ])
  })

  it("matches the namesake on the Player's pro team", async () => {
    const { attachOurs } = await import('@/lib/fantasy/sync')
    const row = { id: 'fl_1', sport: 'baseball' as const }
    const dodger = lineupPlayer(19)
    const royal = lineupPlayer(7)
    await attachOurs(db, row, [dodger])
    await attachOurs(db, row, [royal])
    expect(dodger.playerId).toBe('pl_catcher')
    expect(royal.playerId).toBe('pl_pitcher')
  })

  it('matches neither without a team to tell them apart', async () => {
    const { attachOurs } = await import('@/lib/fantasy/sync')
    const free = lineupPlayer(null)
    await attachOurs(db, { id: 'fl_1', sport: 'baseball' }, [free])
    expect(free.playerId).toBeNull()
  })
})
