/**
 * Players who share a name (the NFL's two Justin Jeffersons): a Leg is
 * matched to the one on its team or Game, never the other, and Legs
 * already stored on the wrong one are matched again by migration 0041.
 * Real queries on Bun's SQLite; Kalshi is a stand-in. Bun only.
 */

import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { Database } from '@/lib/db'
import type { KalshiAccount, KalshiMarket } from '@/lib/kalshi/client'

vi.mock('@/lib/kalshi/client', () => ({
  target: (_account: unknown, id: string) =>
    Promise.resolve(
      id === 'tgt_jj'
        ? {
            id,
            type: 'football_player',
            details: { first_name: 'Justin', last_name: 'Jefferson' },
          }
        : { id, type: 'football_team', name: 'Minnesota', details: {} },
    ),
  milestoneFor: () => Promise.resolve(null),
}))

const account = { keyId: 'k', signer: {} } as unknown as KalshiAccount
const EVENT = 'KXNFLRECYDS-26DEC10MINNE'
const TICKER = `${EVENT}-MINJJEFFERSON18-80`

type Sqlite = { run: (sql: string) => unknown }
let db: Database
let sqlite: Sqlite

async function seed() {
  const s = await import('@/lib/db/schema')
  await db.insert(s.teams).values([
    {
      id: 'tm_min',
      league: 'nfl',
      name: 'Minnesota Vikings',
      abbreviation: 'MIN',
    },
    {
      id: 'tm_ne',
      league: 'nfl',
      name: 'New England Patriots',
      abbreviation: 'NE',
    },
    {
      id: 'tm_cle',
      league: 'nfl',
      name: 'Cleveland Browns',
      abbreviation: 'CLE',
    },
  ])
  // The linebacker first, as the old match took whichever came first.
  await db.insert(s.players).values([
    { id: 'pl_lb', league: 'nfl', name: 'Justin Jefferson', teamId: 'tm_cle' },
    { id: 'pl_wr', league: 'nfl', name: 'Justin Jefferson', teamId: 'tm_min' },
  ])
  await db.insert(s.games).values({
    id: 'gm_minne',
    league: 'nfl',
    sportsDay: '2026-12-10',
    startsAt: '2026-12-11T01:15:00Z',
    status: 'in_progress',
    awayTeamId: 'tm_min',
    homeTeamId: 'tm_ne',
    updatedAt: '2026-12-10T00:00:00Z',
  })
}

function market(strike: Record<string, string>): KalshiMarket {
  return { ticker: TICKER, event_ticker: EVENT, custom_strike: strike }
}

describe.skipIf(!isBun)('Players who share a name', () => {
  beforeEach(async () => {
    const fresh = await sqliteDb()
    db = fresh.db as unknown as Database
    sqlite = fresh.sqlite as Sqlite
    await seed()
  })

  it("matches a Leg to the namesake on the strike's team", async () => {
    const { subjectFor } = await import('@/lib/kalshi/matching')
    const m = market({ football_player: 'tgt_jj', football_team: 'tgt_min' })
    expect(await subjectFor(account, db, m, 'nfl', 'gm_minne')).toEqual({
      teamId: 'tm_min',
      playerId: 'pl_wr',
    })
  })

  it("matches by the ticker's team code without a team in the strike", async () => {
    const { subjectFor } = await import('@/lib/kalshi/matching')
    const m = market({ football_player: 'tgt_jj' })
    expect(await subjectFor(account, db, m, 'nfl', 'gm_minne')).toEqual({
      teamId: null,
      playerId: 'pl_wr',
    })
  })

  it("falls back to the Game's teams when the ticker has no code", async () => {
    const { subjectFor } = await import('@/lib/kalshi/matching')
    const m = {
      ...market({ football_player: 'tgt_jj' }),
      ticker: `${EVENT}-JJEFFERSON18-80`,
    }
    expect((await subjectFor(account, db, m, 'nfl', 'gm_minne')).playerId).toBe(
      'pl_wr',
    )
  })

  it('matches no Player when nothing tells them apart', async () => {
    const { subjectFor } = await import('@/lib/kalshi/matching')
    const m = {
      ...market({ football_player: 'tgt_jj' }),
      ticker: `${EVENT}-JJEFFERSON18-80`,
    }
    expect((await subjectFor(account, db, m, 'nfl', null)).playerId).toBeNull()
  })

  it('migration 0041 moves stored Legs to the right namesake, idempotently', async () => {
    const s = await import('@/lib/db/schema')
    const { eq } = await import('drizzle-orm')
    await db
      .insert(s.user)
      .values({ id: 'vw_1', name: 'Viewer', email: 'viewer@example.com' })
    await db.insert(s.predictions).values({
      id: 'pr_1',
      viewerId: 'vw_1',
      marketTicker: 'KXMVE-1',
      kind: 'combo',
      side: 'yes',
      title: 'combo',
      contracts: 1,
      cost: 1,
      status: 'open',
      openedAt: '2026-12-10T00:00:00Z',
      updatedAt: '2026-12-10T00:00:00Z',
    })
    const leg = {
      predictionId: 'pr_1',
      marketTicker: TICKER,
      eventTicker: EVENT,
      side: 'yes' as const,
      title: 'Justin Jefferson: 80+ receiving yards',
    }
    await db.insert(s.predictionLegs).values([
      // On the wrong namesake, with the Leg's team.
      {
        ...leg,
        position: 0,
        gameId: 'gm_minne',
        teamId: 'tm_min',
        playerId: 'pl_lb',
      },
      // Wrong, with only the Game to go on.
      {
        ...leg,
        position: 1,
        gameId: 'gm_minne',
        teamId: null,
        playerId: 'pl_lb',
      },
      // Wrong, and nothing to tell them apart: unmatched.
      { ...leg, position: 2, gameId: null, teamId: null, playerId: 'pl_lb' },
      // Already right: kept.
      {
        ...leg,
        position: 3,
        gameId: 'gm_minne',
        teamId: 'tm_min',
        playerId: 'pl_wr',
      },
    ])
    await db.insert(s.players).values({
      id: 'pl_solo',
      league: 'nfl',
      name: 'Daniel Jones',
      teamId: 'tm_cle',
    })
    // A name only one Player has stays, whatever its team says.
    await db.insert(s.predictionLegs).values({
      ...leg,
      position: 4,
      gameId: 'gm_minne',
      teamId: 'tm_min',
      playerId: 'pl_solo',
    })
    const sql = readFileSync(
      join(process.cwd(), 'drizzle/0041_relink_namesake_players.sql'),
      'utf8',
    )
    const migrate = () => {
      for (const statement of sql.split('--> statement-breakpoint'))
        if (statement.trim()) sqlite.run(statement)
    }
    const linked = async () =>
      (
        await db
          .select({
            position: s.predictionLegs.position,
            playerId: s.predictionLegs.playerId,
          })
          .from(s.predictionLegs)
          .where(eq(s.predictionLegs.predictionId, 'pr_1'))
          .orderBy(s.predictionLegs.position)
      ).map((r) => r.playerId)
    migrate()
    const want = ['pl_wr', 'pl_wr', null, 'pl_wr', 'pl_solo']
    expect(await linked()).toEqual(want)
    migrate()
    expect(await linked()).toEqual(want)
  })
})
