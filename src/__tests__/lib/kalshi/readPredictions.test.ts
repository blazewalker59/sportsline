/**
 * The Predictions screen's read, on the real migrations: each Prediction
 * gets exactly its own Legs in their order and its own market's history
 * (for its side), across more Predictions than one statement binds, with
 * Combos, Legs on the same markets, settled ones and markets not stored.
 * Bun only.
 */

import { sql as raw } from 'drizzle-orm'
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { asWritten } from '../../helpers/asWritten'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { Database } from '@/lib/db'

const NOW = new Date('2026-10-17T20:00:00Z')
const OPEN = 70
const SETTLED = 110 // the read shows the latest 100

/** Prediction i: a Combo of 1 + i % 4 Legs, or a single. */
const kindOf = (i: number) => (i % 3 === 0 ? 'single' : 'combo')
const legCount = (i: number) => (kindOf(i) === 'single' ? 1 : 1 + (i % 4))
const tickerOf = (i: number) => `KX-${i}`
const idOf = (i: number) => `${i === 5 ? 'u2' : 'u1'}~p${i}`
const numberOf = (id: string) => Number(id.slice('u1~p'.length))
const sideOf = (i: number) => (i % 2 === 0 ? 'yes' : 'no')

describe.skipIf(!isBun)('readPredictions', () => {
  let db: Database

  beforeAll(async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(NOW)
    const fresh = await sqliteDb()
    db = fresh.db as unknown as Database
    const run = (sql: string) => fresh.sqlite.run(sql)
    run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0),('u2','W','w@example.com',1,0,0)",
    )
    run(
      `INSERT INTO teams (id, league, name, abbreviation) VALUES ('tm_a','nfl','A','A'),('tm_b','nfl','B','B')`,
    )
    run(`INSERT INTO games (id, league, sports_day, starts_at, status, away_team_id, home_team_id, away_score, home_score, updated_at)
      VALUES ('gm_1','nfl','2026-10-17','2026-10-17T17:00:00Z','live','tm_a','tm_b',14,10,'')`)
    for (let i = 0; i < OPEN + SETTLED; i++) {
      const open = i < OPEN
      const at = new Date(NOW.getTime() - (i + 1) * 60_000).toISOString()
      run(`INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,result,pnl,opened_at,settled_at,updated_at)
        VALUES ('${idOf(i)}','${i === 5 ? 'u2' : 'u1'}','${tickerOf(i)}','${kindOf(i)}','${sideOf(i)}','P${i}',10,${(i % 9) + 1},'${open ? 'open' : i % 2 ? 'settled' : 'closed'}',${open ? 'NULL' : "'won'"},${open ? 'NULL' : 3},'${at}',${open ? 'NULL' : `'${at}'`},'${at}')`)
      // Legs stored out of order: the read puts them in position order.
      for (let k = legCount(i) - 1; k >= 0; k--)
        run(`INSERT INTO prediction_legs (prediction_id,position,market_ticker,event_ticker,side,title,game_id)
          VALUES ('${idOf(i)}',${k},'LEG-${i % 7}-${k}','EV-${i}','${k % 2 ? 'no' : 'yes'}','P${i} leg ${k}',${k === 0 ? "'gm_1'" : 'NULL'})`)
    }
    // Markets for most tickers (some missing), a few Legs already decided.
    for (let t = 0; t < OPEN + SETTLED; t++)
      if (t % 5 !== 4)
        run(
          `INSERT INTO kalshi_markets (ticker,event_ticker,title,yes_bid,yes_ask,updated_at) VALUES ('KX-${t}','EV','M',0.${40 + (t % 10)},0.${50 + (t % 10)},'')`,
        )
    for (let a = 0; a < 7; a++)
      for (let k = 0; k < 4; k++)
        run(
          `INSERT INTO kalshi_markets (ticker,event_ticker,title,yes_bid,yes_ask,result,updated_at) VALUES ('LEG-${a}-${k}','EV','L',0.${20 + a},0.${30 + a},${(a + k) % 5 === 0 ? "'yes'" : (a + k) % 5 === 1 ? "'no'" : 'NULL'},'')`,
        )
    // History: within the day and older, for open tickers, out of order.
    for (let t = 0; t < OPEN + 5; t++)
      for (const hoursAgo of [30, 3, 1, 2])
        run(
          `INSERT INTO kalshi_prices (ticker, at, chance) VALUES ('KX-${t}','${new Date(NOW.getTime() - hoursAgo * 3_600_000).toISOString().slice(0, 16)}',0.${10 + hoursAgo})`,
        )
  })

  afterAll(() => {
    vi.useRealTimers()
  })

  const read = async (openOnly = false) => {
    const { readPredictions } = await import('@/lib/kalshi/read')
    return readPredictions(
      {
        db,
        viewer: { id: 'u1', name: 'V', email: 'v@example.com', image: null },
      },
      { openOnly },
    )
  }

  it('gives each Prediction exactly its own Legs, in order', async () => {
    const all = await read()
    // Open first (newest first), then the latest 100 settled; not u2's.
    expect(all).toHaveLength(OPEN - 1 + 100)
    expect(all.some((p) => p.id === idOf(5))).toBe(false)
    for (const p of all) {
      const i = numberOf(p.id)
      expect(
        p.legs.map((l) => l.title),
        p.id,
      ).toEqual(Array.from({ length: legCount(i) }, (_, k) => `P${i} leg ${k}`))
      expect(p.legs[0].game?.id).toBe('gm_1')
      for (const [k, leg] of p.legs.entries()) {
        const result = (i % 7) + k
        expect(leg.status, `${p.id} leg ${k}`).toBe(
          result % 5 === 0
            ? k % 2
              ? 'lost'
              : 'won'
            : result % 5 === 1
              ? k % 2
                ? 'won'
                : 'lost'
              : 'pending',
        )
      }
    }
  })

  it('says the most each open one can still pay', async () => {
    for (const p of await read()) {
      const lost = p.legs.some((l) => l.status === 'lost')
      const allWon = p.legs.every((l) => l.status === 'won')
      expect(p.maxPayout, p.id).toBe(
        p.status !== 'open'
          ? undefined
          : p.kind === 'combo' && (p.side === 'yes' ? lost : allWon)
            ? 0
            : 10,
      )
    }
  })

  it('gives each open Prediction its own market’s day of history, for its side', async () => {
    const all = await read()
    for (const p of all) {
      const i = numberOf(p.id)
      if (p.status !== 'open') {
        expect(p.history, p.id).toEqual([])
        continue
      }
      // The last 24 hours, oldest first, flipped for a no.
      const points = [0.13, 0.12, 0.11]
      expect(
        p.history.map((h) => h.chance),
        p.id,
      ).toEqual(points.map((c) => (sideOf(i) === 'yes' ? c : 1 - c)))
    }
  })

  it('reads just the open ones, without history, for the Stakes', async () => {
    const open = await read(true)
    const all = await read()
    expect(open).toEqual(
      all
        .filter((p) => p.status === 'open')
        .map((p) => ({ ...p, history: [] })),
    )
  })

  it('says a Leg settled in between, keeping the status older apps know', async () => {
    await asWritten(db)
    db.run(
      raw`UPDATE kalshi_markets SET result = 'scalar', settlement_value = 0.73, yes_bid = 0, yes_ask = 1 WHERE ticker = 'LEG-0-2'`,
    )
    const all = await read()
    const legs = all
      .filter((p) => numberOf(p.id) % 7 === 0 && p.legs.length > 2)
      .map((p) => p.legs[2])
    expect(legs.length).toBeGreaterThan(0)
    for (const leg of legs)
      expect(leg).toMatchObject({
        status: 'pending',
        settled: 'between',
        chance: 0.73,
      })
    // Every other Leg goes without the field.
    expect(
      all.flatMap((p) => p.legs).filter((l) => 'settled' in l),
    ).toHaveLength(legs.length)
  })
})
