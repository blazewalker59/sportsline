import { describe, expect, it } from 'vitest'
import { getTableColumns, getTableName, sql } from 'drizzle-orm'
import { atomicBatch } from '../../helpers/atomicBatch'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { Database } from '@/lib/db'
import * as t from '@/lib/db/schema'
import { registerSealing, sealer, setState, stateOf } from '@/lib/sealed/keys'
import { check, clearCopies, openAll, sealAll } from '@/lib/sealed/move'
import { SEALED_TABLES, SHARED } from '@/lib/sealed/tables'

const SECRET = Buffer.alloc(32, 7).toString('base64')
const AT = '2026-12-01T00:00:00.000Z'
const MARKET = 'KXMADEUP-26DEC01-HCH'

/** Two made-up people on one market, in one league, each with everything. */
async function people() {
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
async function browse(db: Database, except: Array<string> = ['plain_rows']) {
  const names = await db.all<{ name: string }>(
    sql`select name from sqlite_master where type = 'table'`,
  )
  const out: Array<string> = []
  for (const { name } of names)
    if (!except.includes(name))
      out.push(JSON.stringify(await db.all(sql.raw(`select * from "${name}"`))))
  return out.join('\n')
}

const SAYS =
  /KXMADEUP|Harbor City|Sunday Crew|Gridiron|555123|4040715|pl_doe|gm_madeup|Jo Doe|88\.25|21\.5/

describe.skipIf(!isBun)('sealing what somebody already has', () => {
  it('leaves nothing to read, loses nothing, and can be undone', async () => {
    const { db } = await people()
    const before = await browse(db, ['data_keys', 'plain_rows'])
    expect(before).toMatch(SAYS)
    for (const owner of ['ann', 'bob', SHARED]) await sealAll(db, owner)
    expect(await browse(db)).not.toMatch(SAYS)
    expect(await check(db, 'ann')).toMatchObject({
      plain: 0,
      unopened: 0,
      copiesChanged: 0,
    })
    expect((await check(db, 'ann')).copiesSame).toBeGreaterThan(5)

    const s = await sealer(db, 'ann')
    const id = `ann~${MARKET}`
    const row = await db
      .select()
      .from(t.predictions)
      .where(s.is(t.predictions.id, id))
      .get()
    expect(s.open(t.predictions, row!)).toMatchObject({
      id,
      marketTicker: MARKET,
      contracts: 40,
      cost: 21.5,
      side: 'yes',
    })

    for (const owner of ['ann', 'bob', SHARED]) await openAll(db, owner)
    const sorted = (text: string) =>
      text.split('\n').map((l) =>
        JSON.stringify(
          JSON.parse(l)
            .map((r: unknown) => JSON.stringify(r))
            .sort(),
        ),
      )
    expect(sorted(await browse(db, ['data_keys', 'plain_rows']))).toEqual(
      sorted(before),
    )
  })

  it('looks nothing alike for two people with the same things', async () => {
    const { db } = await people()
    await sealAll(db, 'ann')
    await sealAll(db, 'bob')
    const legs = await db.select().from(t.predictionLegs)
    expect(new Set(legs.map((l) => l.gameId)).size).toBe(2)
    expect(new Set(legs.map((l) => l.title)).size).toBe(4)
    // And one person's own still match, which is how a Game finds them.
    const s = await sealer(db, 'everyone')
    const found = await db
      .select()
      .from(t.predictionLegs)
      .where(s.any(t.predictionLegs.gameId, ['gm_madeup']))
    expect(s.opened(t.predictionLegs, found).map((l) => l.gameId)).toEqual(
      Array(4).fill('gm_madeup'),
    )
  })

  it('opens nowhere but in its own row', async () => {
    const { db } = await people()
    await sealAll(db, 'ann')
    const s = await sealer(db, 'ann')
    const row = (await db
      .select()
      .from(t.predictions)
      .where(s.is(t.predictions.id, `ann~${MARKET}`))
      .get())!
    expect(() =>
      s.open(t.predictions, { ...row, cost: row.contracts }),
    ).toThrow('Couldn’t open a row of predictions')
    expect(() => s.open(t.predictions, { ...row, id: 'ann~KXOTHER' })).toThrow(
      'Couldn’t open',
    )
    // Nor with another person's key, and the error says nothing of it.
    const bob = await sealer(db, 'bob')
    expect(() => bob.open(t.predictions, row)).toThrow('No key here')
  })

  it('takes up where it stopped, whatever is written meanwhile', async () => {
    const { db } = await people()
    await setState(db, 'ann', 'moving')
    const s = await sealer(db, 'ann')
    // Written sealed while an older plain one is still there.
    await db.insert(t.cashOuts).values(
      s.row(t.cashOuts, {
        id: 'new-sale',
        viewerId: 'ann',
        predictionId: `ann~${MARKET}`,
        marketTicker: MARKET,
        title: 'Harbor City wins',
        kind: 'single' as const,
        side: 'yes' as const,
        count: 5,
        method: 'order' as const,
        status: 'filled' as const,
        createdAt: AT,
        updatedAt: AT,
      }),
    )
    const sales = async () =>
      s
        .opened(
          t.cashOuts,
          await db
            .select()
            .from(t.cashOuts)
            .where(s.is(t.cashOuts.marketTicker, MARKET, 'ann')),
        )
        .map((c) => c.count)
        .sort()
    // (Bob's is plain under the same market: whose is asked for beside it.)
    expect(await sales()).toEqual([10, 10, 5])
    await sealAll(db, 'ann')
    await sealAll(db, 'ann')
    expect(await stateOf(db, 'ann')).toBe('sealed')
    expect((await check(db, 'ann')).plain).toBe(0)
  })

  it('clears the plain copies only when told how many', async () => {
    const { db } = await people()
    await sealAll(db, 'ann')
    await expect(clearCopies(db, 'ann', 1)).rejects.toThrow('copies, not 1')
    const { copiesSame } = await check(db, 'ann')
    await clearCopies(db, 'ann', copiesSame)
    expect((await check(db, 'ann')).copiesSame).toBe(0)
  })
})

/** Columns left readable, each on purpose (docs/adr/0028). */
const READABLE =
  /^(id|viewerId|status|position|enabled|whoHasEnabled|provider|sport|season|week|final|complete|starter|matchupPeriod|sportsDay|at|method|rank|games|picks|placedVia|key|tokenId|agentName|deviceTokenId|deviceName|requestId|approvedDay|responseStatus|cashOutId|chance|yesBid|yesAsk|lastPrice|result|settlementValue|readAt|\w+At|side)$/

describe('what’s sealed', () => {
  it('every column is accounted for', () => {
    const left = SEALED_TABLES.flatMap(([table, spec]) =>
      Object.keys(getTableColumns(table))
        .filter(
          (c) =>
            !spec.ids?.[c] &&
            !spec.matches?.[c] &&
            !spec.seals?.includes(c) &&
            !(spec.box && c in spec.box.blank) &&
            !READABLE.test(c),
        )
        .map((c) => `${getTableName(table)}.${c}`),
    )
    expect(left).toEqual([])
  })
})
