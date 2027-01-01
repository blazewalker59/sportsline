/** Made-up people with a little of everything, for the sealing tests. */

import { sql } from 'drizzle-orm'
import { atomicBatch } from './atomicBatch'
import { sqliteDb } from './sqliteDb'
import type { Database } from '@/lib/db'
import * as t from '@/lib/db/schema'
import { registerSealing } from '@/lib/sealed/keys'

export const SECRET = Buffer.alloc(32, 7).toString('base64')
export const AT = '2026-12-01T00:00:00.000Z'
export const MARKET = 'KXMADEUP-26DEC01-HCH'

/** Two made-up people on one market, in one league, each with everything. */
export async function people() {
  const { sqlite, db: bun } = await sqliteDb()
  sqlite.run('PRAGMA foreign_keys = ON')
  atomicBatch(sqlite, bun as never)
  const db = bun as unknown as Database
  registerSealing({ DB: sqlite, ROW_ENCRYPTION_KEY: SECRET })
  for (const id of ['ann', 'bob']) {
    await db.insert(t.user).values({
      id,
      name: id,
      email: `${id}@example.invalid`,
      emailVerified: true,
    })
    const prediction = `${id}~${MARKET}`
    const league = `${id}~football~555123`
    await db.insert(t.predictions).values({
      id: prediction,
      viewerId: id,
      marketTicker: MARKET,
      kind: 'single',
      side: 'yes',
      title: 'Harbor City wins',
      contracts: 40,
      cost: 21.5,
      status: 'open',
      openedAt: AT,
      updatedAt: AT,
    })
    await db.insert(t.predictionLegs).values(
      [0, 1].map((position) => ({
        predictionId: prediction,
        position,
        marketTicker: `${MARKET}-${position}`,
        eventTicker: 'KXMADEUP-26DEC01',
        side: 'yes' as const,
        title: 'Harbor City wins',
        gameId: 'gm_madeup',
        teamId: 'tm_hch',
        playerId: position ? 'pl_doe' : null,
      })),
    )
    await db.insert(t.alertMarks).values([
      { key: `settled:${prediction}`, at: AT },
      { key: `leg:${prediction}:1`, at: AT },
    ])
    await db.insert(t.fantasyLeagues).values({
      id: league,
      viewerId: id,
      sport: 'football',
      leagueId: '555123',
      season: 2026,
      teamId: 4,
      name: 'Sunday Crew',
      teamName: 'Gridiron Gulls',
      matchup: { leagueName: 'Sunday Crew' } as never,
      updatedAt: AT,
    })
    await db.insert(t.fantasyPlayers).values({
      leagueRowId: league,
      espnId: 4040715,
      side: 'mine',
      playerId: 'pl_doe',
      starter: true,
    })
    await db.insert(t.fantasyScorePoints).values({
      leagueRowId: league,
      at: AT,
      matchupPeriod: 3,
      mine: 88.25,
      opponent: 61.5,
    })
    await db.insert(t.fantasyMoves).values({
      id: `${id}-move`,
      viewerId: id,
      leagueRowId: league,
      kind: 'add' as never,
      add: { name: 'Jo Doe' } as never,
      bid: 12,
      status: 'done' as never,
      createdAt: AT,
      updatedAt: AT,
    })
    await db.insert(t.cashOuts).values({
      id: `${id}-sale`,
      viewerId: id,
      predictionId: prediction,
      marketTicker: MARKET,
      title: 'Harbor City wins',
      kind: 'single',
      side: 'yes',
      count: 10,
      method: 'order',
      status: 'filled',
      createdAt: AT,
      updatedAt: AT,
    })
  }
  await db.insert(t.kalshiMarkets).values({
    ticker: MARKET,
    eventTicker: 'KXMADEUP-26DEC01',
    title: 'Harbor City wins',
    yesBid: 0.5,
    yesAsk: 0.52,
    updatedAt: AT,
  })
  await db.insert(t.kalshiPrices).values(
    ['2026-12-01T00:00', '2026-12-01T00:01'].map((at) => ({
      ticker: MARKET,
      at,
      chance: 0.5,
    })),
  )
  return { sqlite, db }
}

/** Every row of every table, as text: what browsing the database shows. */
export async function browse(
  db: Database,
  except: Array<string> = ['plain_rows'],
) {
  const names = await db.all<{ name: string }>(
    sql`select name from sqlite_master where type = 'table'`,
  )
  const out: Array<string> = []
  for (const { name } of names)
    if (!except.includes(name))
      out.push(JSON.stringify(await db.all(sql.raw(`select * from "${name}"`))))
  return out.join('\n')
}

export const SAYS =
  /KXMADEUP|Harbor City|Sunday Crew|Gridiron|555123|4040715|pl_doe|gm_madeup|Jo Doe|88\.25|21\.5/
