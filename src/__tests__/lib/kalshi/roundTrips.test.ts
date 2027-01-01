/**
 * How many trips to D1 the Predictions screen and the Record take for a
 * Viewer with hundreds of Predictions: a few, however many they have. Bun
 * only.
 */

import { beforeAll, describe, expect, it } from 'vitest'
import { countingD1 } from '../../helpers/roundTrips'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { ViewerContext } from '@/lib/viewer/context'

// Sealing each test's rows first is trips of its own.
describe.skipIf(!isBun || process.env.SEALED_ROWS)('trips to D1', () => {
  let counted: ReturnType<typeof countingD1>
  let ctx: ViewerContext

  /** `n` settled Predictions, about four Legs each on its own market. */
  beforeAll(async () => {
    const { sqlite } = await sqliteDb()
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0),('u2','W','w@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO kalshi_accounts (viewer_id, key_id, key_type, key_ciphertext, key_iv, scopes, status, connected_at) VALUES ('u1','k','rsa','x','x','[]','ok','')",
    )
    sqlite.run(
      "INSERT INTO teams (id, league, name, abbreviation) VALUES ('a','nfl','A','A'),('b','nfl','B','B')",
    )
    let leg = 0
    const add = (viewer: string, i: number) => {
      const id = `${viewer}~${i}`
      const at = new Date(Date.UTC(2026, 9, 1) + i * 3_600_000).toISOString()
      sqlite.run(
        `INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,result,payout,pnl,opened_at,settled_at,updated_at) VALUES ('${id}','${viewer}','P-${id}','combo','yes','T',2,1,'settled','won',2,1,'${at}','${at}','${at}')`,
      )
      for (let l = 0; l < 3 + (i % 10 < 7 ? 1 : 0); l++) {
        const n = leg++
        if (n % 3 === 0)
          sqlite.run(
            `INSERT INTO games (id,league,sports_day,starts_at,status,away_team_id,home_team_id,updated_at) VALUES ('g${n}','nfl','2026-10-01','${at}','final','a','b','')`,
          )
        sqlite.run(
          `INSERT INTO prediction_legs (prediction_id,position,market_ticker,event_ticker,side,title,game_id) VALUES ('${id}',${l},'KXNFLGAME-${n}','KXNFLGAME-${n}','yes','L','g${n - (n % 3)}')`,
        )
        sqlite.run(
          `INSERT INTO kalshi_markets (ticker,event_ticker,title,status,result,updated_at) VALUES ('KXNFLGAME-${n}','KXNFLGAME-${n}','M','settled','${n % 5 ? 'yes' : 'no'}','')`,
        )
      }
    }
    for (let i = 0; i < 366; i++) add('u1', i)
    for (let i = 0; i < 5; i++) add('u2', i)
    counted = countingD1(sqlite)
    const { dbFromD1 } = await import('@/lib/db')
    ctx = {
      db: dbFromD1(counted.d1),
      env: {},
      viewer: { id: 'u1' },
    } as unknown as ViewerContext
  })

  it('reads the whole Record in two', async () => {
    const { readRecordSummary, recordSummaryInput } =
      await import('@/lib/kalshi/recordSummary')
    counted.reset()
    const summary = await readRecordSummary(
      ctx,
      recordSummaryInput.parse({ range: 'all' }),
      Date.UTC(2026, 11, 24),
    )
    expect(summary.record.totals.count).toBe(366)
    // The Legs, then their markets.
    expect(counted.stats.trips).toBe(2)
  })

  it('has every Leg on it, in order, with its result', async () => {
    const { readPredictionRecord } = await import('@/lib/kalshi/read')
    const record = await readPredictionRecord(ctx)
    expect(record).toHaveLength(366)
    // Predictions 0–6 of each ten have four Legs, the rest three.
    expect(record.flatMap((r) => r.legs)).toHaveLength(366 * 3 + 258)
    // Every fifth market went the other way.
    expect(record[0].legs.map((l) => l.status)).toEqual([
      'lost',
      'won',
      'won',
      'won',
    ])
  })

  it('reads the Predictions screen in three', async () => {
    const { readPredictions } = await import('@/lib/kalshi/read')
    counted.reset()
    const shown = await readPredictions(ctx)
    expect(shown).toHaveLength(100)
    expect(shown.every((p) => p.legs.every((l) => l.game !== null))).toBe(true)
    expect(counted.stats.trips).toBe(3)
  })
})
