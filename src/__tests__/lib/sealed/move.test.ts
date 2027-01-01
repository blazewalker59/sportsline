import { describe, expect, it } from 'vitest'
import { SQLiteTable } from 'drizzle-orm/sqlite-core'
import { eq, getTableColumns, getTableName, is } from 'drizzle-orm'
import { AT, MARKET, SAYS, browse, people } from '../../helpers/madeUpPeople'
import { isBun } from '../../helpers/sqliteDb'
import * as t from '@/lib/db/schema'
import { sealer, setState, stateOf } from '@/lib/sealed/keys'
import { check, clearCopies, openAll, sealAll } from '@/lib/sealed/move'
import { SEALED_TABLES, SHARED } from '@/lib/sealed/tables'

describe.skipIf(!isBun || process.env.SEALED_ROWS)(
  'sealing what somebody already has',
  () => {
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
      expect(() =>
        s.open(t.predictions, { ...row, id: 'ann~KXOTHER' }),
      ).toThrow('Couldn’t open')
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
      expect((await stateOf(db, 'ann'))?.state).toBe('sealed')
      expect((await check(db, 'ann')).plain).toBe(0)
    })

    it('keeps the one already sealed, even once the move is done', async () => {
      const { db } = await people()
      await db.update(t.fantasyLeagues).set({ position: 3 })
      const mine = eq(t.fantasyLeagues.viewerId, 'ann')
      const [was] = await db.select().from(t.fantasyLeagues).where(mine)
      await sealAll(db, 'ann')
      await db.insert(t.fantasyLeagues).values({ ...was, position: null })
      await sealAll(db, 'ann')
      await openAll(db, 'ann')
      expect(await db.select().from(t.fantasyLeagues).where(mine)).toEqual([
        was,
      ])
    })

    it('clears the plain copies only when told how many', async () => {
      const { db } = await people()
      await sealAll(db, 'ann')
      await expect(clearCopies(db, 'ann', 1)).rejects.toThrow('copies, not 1')
      const { copiesSame } = await check(db, 'ann')
      await clearCopies(db, 'ann', copiesSame)
      expect((await check(db, 'ann')).copiesSame).toBe(0)
    })
  },
)

/** Columns left readable, each on purpose (docs/adr/0028). */
const READABLE =
  /^(id|viewerId|status|position|enabled|whoHasEnabled|provider|sport|season|week|final|complete|starter|matchupPeriod|sportsDay|at|method|rank|games|picks|placedVia|key|tokenId|agentName|deviceTokenId|deviceName|requestId|approvedDay|responseStatus|cashOutId|chance|yesBid|yesAsk|lastPrice|result|settlementValue|readAt|\w+At|side|part|rev|count)$/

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

  /** Tables with nobody's picks or leagues in them (docs/adr/0028). */
  const READABLE_TABLES = new Set([
    // Accounts, sign-ins and devices.
    ...['user', 'session', 'account', 'verification', 'sign_up_list'],
    ...['push_subscriptions', 'live_activity_phones', 'api_tokens'],
    // Connections: who's linked, their secrets sealed already.
    ...['kalshi_accounts', 'kalshi_trade_keys', 'espn_accounts'],
    // Settings, Follows and reactions.
    ...['follows', 'reactions', 'league_settings', 'read_markers'],
    ...['alert_settings', 'live_activity_settings', 'viewer_settings'],
    ...['live_activity_switch', 'lineup_alert_switch'],
    // Sports, the same for everyone.
    ...['teams', 'players', 'source_ids', 'games', 'timeline_items'],
    ...['timeline_changes', 'item_players', 'empty_days', 'sharp_picks'],
    // Its own: marks are sealed by `mark`, copies cleared by `clearCopies`.
    ...['alert_marks', 'data_keys', 'plain_rows', 'error_events', 'job_runs'],
  ])

  it('every table is accounted for', () => {
    const placed = new Set(SEALED_TABLES.map(([table]) => getTableName(table)))
    const all = (Object.values(t) as Array<unknown>).flatMap((table) =>
      is(table, SQLiteTable) ? [getTableName(table)] : [],
    )
    expect(
      all.filter((name) => !placed.has(name) && !READABLE_TABLES.has(name)),
    ).toEqual([])
  })
})
