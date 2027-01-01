/**
 * The Record's settled part, kept many Predictions to a row (docs/adr/0029),
 * always says what the rows themselves do: whatever is written, in whatever
 * order, sealed or not. Bun only.
 */

import { beforeEach, describe, expect, it } from 'vitest'
import { and, asc, eq, like } from 'drizzle-orm'
import { atomicBatch } from '../../helpers/atomicBatch'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { RecordEntry } from '@/lib/kalshi/record'
import type { Database } from '@/lib/db'
import * as t from '@/lib/db/schema'
import { legStatus } from '@/lib/kalshi/legState'
import { keepEntries, readEntries } from '@/lib/kalshi/recordParts'
import { buildRecord, calibrationOf } from '@/lib/kalshi/record'
import { registerSealing, sealer } from '@/lib/sealed/keys'
import { openAll, sealAll } from '@/lib/sealed/move'

const AT = '2026-12-01T00:00:00.000Z'

describe.skipIf(!isBun || process.env.SEALED_ROWS)('the Record’s parts', () => {
  let db: Database
  let n = 0

  /** Row by row, each value opened by itself. */
  const byRow = async (viewerId: string): Promise<Array<RecordEntry>> => {
    const s = await sealer(db, viewerId)
    const mine = s.opened(
      t.predictions,
      await db
        .select()
        .from(t.predictions)
        .where(eq(t.predictions.viewerId, viewerId)),
    )
    const legs = s.opened(
      t.predictionLegs,
      await db
        .select()
        .from(t.predictionLegs)
        .where(like(t.predictionLegs.predictionId, `${viewerId}~%`))
        .orderBy(asc(t.predictionLegs.position)),
    )
    const results = new Map(
      (await db.select().from(t.kalshiMarkets)).map((m) => [
        m.ticker,
        m.result,
      ]),
    )
    return mine
      .sort((a, b) => (a.marketTicker < b.marketTicker ? -1 : 1))
      .map((r) => ({
        id: r.id,
        kind: r.kind,
        title: r.title,
        cost: r.cost,
        status: r.status,
        result: r.result,
        pnl: r.pnl,
        ...(r.sold && { sold: r.sold }),
        madeAt: r.tradedAt ?? r.openedAt,
        settledAt: r.settledAt,
        entryChance: r.contracts > 0 ? r.cost / r.contracts : null,
        legs: legs
          .filter((l) => l.predictionId === r.id)
          .map((l) => ({
            series: l.eventTicker.split('-')[0],
            playerProp: l.playerId !== null,
            status: legStatus(l.side, results.get(l.marketTicker)).status,
          })),
      }))
  }
  const same = async (viewerId = 'ann') =>
    expect(JSON.stringify(await readEntries(db, viewerId))).toBe(
      JSON.stringify(await byRow(viewerId)),
    )
  const parts = () => db.select().from(t.recordParts)

  const make = async (viewerId: string, status: 'open' | 'settled') => {
    const i = n++
    const s = await sealer(db, viewerId)
    const id = `${viewerId}~KXNFL-${i}`
    await db.insert(t.predictions).values(
      s.row(t.predictions, {
        id,
        viewerId,
        marketTicker: `KXNFL-${i}`,
        kind: 'combo',
        side: 'yes',
        title: `Made up ${i}`,
        contracts: 10 + i,
        cost: 3.1 + i / 7,
        status,
        result: status === 'open' ? null : i % 3 ? 'lost' : 'won',
        pnl: status === 'open' ? null : i / 3 - 4,
        openedAt: new Date(Date.parse(AT) - i * 7e6).toISOString(),
        settledAt: status === 'open' ? null : AT,
        updatedAt: AT,
      }),
    )
    for (const position of [0, 1]) {
      await db.insert(t.predictionLegs).values(
        s.row(t.predictionLegs, {
          predictionId: id,
          position,
          marketTicker: `LEG-${i % 30}-${position}`,
          eventTicker: `KXNFLGAME-${i}`,
          side: i % 2 ? 'yes' : 'no',
          title: 'Leg',
          playerId: position ? 'pl_1' : null,
          gameId: null,
          teamId: null,
        }),
      )
    }
  }
  const market = (ticker: string, result: string | null) =>
    db
      .insert(t.kalshiMarkets)
      .values({ ticker, eventTicker: 'E', title: 'T', result, updatedAt: AT })
      .onConflictDoUpdate({ target: t.kalshiMarkets.ticker, set: { result } })

  beforeEach(async () => {
    n = 0
    const made = await sqliteDb()
    made.sqlite.run('PRAGMA foreign_keys = ON')
    atomicBatch(made.sqlite, made.db as never)
    db = made.db as unknown as Database
    registerSealing({
      DB: made.sqlite,
      ROW_ENCRYPTION_KEY: Buffer.alloc(32, 7).toString('base64'),
    })
    for (const id of ['ann', 'bob'])
      await db.insert(t.user).values({ id, name: id, email: `${id}@x.invalid` })
    for (let i = 0; i < 20; i++)
      await market(`LEG-${i}-0`, i % 2 ? 'yes' : 'no')
    for (let i = 0; i < 60; i++)
      await make(i % 6 ? 'ann' : 'bob', i % 11 ? 'settled' : 'open')
  })

  it('keeps them once there are a few, and reads the same', async () => {
    await same()
    expect(await keepEntries(db, 'ann')).toBeGreaterThan(40)
    expect(await parts()).toHaveLength(1)
    await same()
    await same('bob')
    expect(await keepEntries(db, 'ann')).toBe(0)
  })

  it('adds up to the same Record', async () => {
    const all = { from: null, to: null }
    await keepEntries(db, 'ann')
    const [a, b] = [await readEntries(db, 'ann'), await byRow('ann')]
    expect(buildRecord(a, all, 'America/New_York')).toEqual(
      buildRecord(b, all, 'America/New_York'),
    )
    expect(calibrationOf(a, all)).toEqual(calibrationOf(b, all))
  })

  it('leaves nothing of theirs to read once sealed', async () => {
    await keepEntries(db, 'ann')
    await sealAll(db, 'ann')
    // Made again from the sealed rows: a plain copy never stays behind.
    await keepEntries(db, 'ann')
    await same()
    const [part] = await parts()
    expect(part.data).toMatch(/^s1\./)
    const rows = JSON.stringify(await db.select().from(t.recordEntries))
    expect(rows).not.toContain('KXNFL')
    await openAll(db, 'ann')
    await same()
  })

  it.each([1, 2, 3, 4, 5, 6])(
    'says what the rows do, whatever is written (%i)',
    async (seed) => {
      let r = seed * 7919
      const next = (of: number) => (r = (r * 48271) % 2147483647) % of
      for (let step = 0; step < 120; step++) {
        const who = next(5) ? 'ann' : 'bob'
        const s = await sealer(db, who)
        const id = `${who}~KXNFL-${next(n)}`
        const one = s.is(t.predictions.id, id)
        const set = (v: object) =>
          db
            .update(t.predictions)
            .set(s.set(t.predictions, { id }, v))
            .where(one)
        const leg = s.is(t.predictionLegs.predictionId, id)
        switch (next(13)) {
          case 0:
          case 1:
          case 2:
            await make(who, next(4) ? 'settled' : 'open')
            break
          case 3:
            await set({ status: 'settled', result: 'won', pnl: next(90) / 7 })
            break
          case 4:
            await set({ status: 'closed', result: null, sold: next(9) })
            break
          case 5:
            await set({ title: `Renamed ${step}`, cost: next(50) + 0.1 })
            break
          case 6:
            await db
              .update(t.predictions)
              .set({ tradedAt: new Date(next(1e9) * 1e3).toISOString() })
              .where(one)
            break
          case 7:
            await market(`LEG-${next(30)}-${next(2)}`, 'scalar')
            break
          case 8:
            await market(
              `LEG-${next(30)}-${next(2)}`,
              ['yes', 'no', '', null][next(4)],
            )
            break
          case 9: {
            const row = (await db.select().from(t.predictionLegs).where(leg))[0]
            if ((row as unknown) === undefined) break
            await db
              .update(t.predictionLegs)
              .set(
                s.row(t.predictionLegs, {
                  ...s.open(t.predictionLegs, row),
                  side: next(2) ? 'yes' : 'no',
                  playerId: next(2) ? 'pl_2' : null,
                }),
              )
              .where(and(leg, eq(t.predictionLegs.position, row.position)))
            break
          }
          case 10:
            await db.delete(t.predictions).where(one)
            break
          case 11:
            await (next(2) ? sealAll(db, who) : openAll(db, who))
            break
          default:
            await keepEntries(db, who)
        }
        await same(who)
      }
    },
  )

  it('keeps nothing that changed while it was being kept', async () => {
    const batch = db.batch.bind(db)
    for (const change of [
      () =>
        db
          .update(t.predictions)
          .set({ cost: 99 })
          .where(eq(t.predictions.id, 'ann~KXNFL-1')),
      () => db.delete(t.predictions).where(eq(t.predictions.id, 'ann~KXNFL-2')),
      () => db.delete(t.predictions).where(eq(t.predictions.viewerId, 'ann')),
      () => keepEntries(db, 'ann'),
    ]) {
      let calls = 0
      db.batch = (async (queries: never) => {
        // Between reading them and writing the part.
        if (++calls === 2) {
          db.batch = batch
          await change()
        }
        return batch(queries)
      }) as typeof db.batch
      await keepEntries(db, 'ann')
      db.batch = batch
      await same()
    }
  })

  it('goes with the account', async () => {
    await keepEntries(db, 'ann')
    await db.delete(t.user).where(eq(t.user.id, 'ann'))
    expect(await parts()).toHaveLength(0)
    expect(await db.select().from(t.recordEntries)).toHaveLength(0)
  })
})
