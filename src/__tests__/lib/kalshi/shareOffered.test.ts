/**
 * Which Predictions have an image to share, against the real migrations on
 * Bun's in-memory SQLite: a win with nothing sold, and one cashed out at a
 * profit with none of it left. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { ViewerContext } from '@/lib/viewer/context'
import {
  cashOuts,
  kalshiMarkets,
  predictionLegs,
  predictions,
  user,
} from '@/lib/db/schema'
import { readPredictionDetail } from '@/lib/kalshi/detailRead'

vi.mock('@/lib/ops/errors', () => ({ reportError: () => Promise.resolve() }))

const AT = '2027-01-09T04:00:00.000Z'

describe.runIf(isBun)('an image to share', () => {
  let ctx: Pick<ViewerContext, 'db' | 'viewer'>

  beforeEach(async () => {
    const { db } = await sqliteDb()
    ctx = { db, viewer: { id: 'u1' } } as unknown as typeof ctx
    await db.insert(user).values({
      id: 'u1',
      name: 'V',
      email: 'v@example.com',
      emailVerified: true,
    } as never)
  })

  const cashOut = (over: object = {}) =>
    ctx.db.insert(cashOuts).values({
      id: 'c1',
      viewerId: 'u1',
      predictionId: 'u1~p1',
      marketTicker: 'KX-1',
      title: 'x',
      kind: 'single',
      side: 'yes',
      count: 4,
      method: 'order',
      status: 'filled',
      createdAt: AT,
      updatedAt: AT,
      ...over,
    } as never)

  const share = async (
    over: Partial<typeof predictions.$inferInsert>,
    /** What its Leg's market came to; null while it's undecided. */
    leg?: null,
  ) => {
    const row = {
      id: 'u1~p1',
      viewerId: 'u1',
      marketTicker: 'KX-1',
      kind: 'single',
      side: 'yes',
      title: 'New York wins',
      contracts: 20,
      cost: 10,
      status: 'settled',
      result: 'won',
      payout: 20,
      pnl: 9.65,
      sold: 0,
      openedAt: AT,
      settledAt: AT,
      updatedAt: AT,
      ...over,
    }
    await ctx.db.insert(predictions).values(row as never)
    await ctx.db.insert(predictionLegs).values({
      predictionId: 'u1~p1',
      position: 0,
      marketTicker: 'KX-1',
      eventTicker: 'KX',
      side: 'yes',
      title: 'New York wins',
    })
    await ctx.db.insert(kalshiMarkets).values({
      ticker: 'KX-1',
      eventTicker: 'KX',
      title: 'x',
      result: leg === null ? null : row.result === 'won' ? 'yes' : 'no',
      updatedAt: AT,
    })
    const d = await readPredictionDetail(ctx, { id: 'u1~p1', window: 'life' })
    return d!.share
  }

  it('is there for a win held to the end', async () => {
    expect(await share({})).not.toBeNull()
  })

  it.each([
    ['it isn’t known whether any was', { sold: null }],
    ['its profit isn’t in', { pnl: null }],
    ['it lost', { result: 'lost', payout: 0, pnl: -10 }],
  ] as const)('isn’t when %s', async (_, over) => {
    expect(await share(over)).toBeNull()
  })

  const words = (s: Awaited<ReturnType<typeof share>>) =>
    s!.post.marks.flatMap((m) => (m.kind === 'text' ? [m.text] : []))
  const closed = {
    status: 'closed',
    result: null,
    payout: 14.5,
    pnl: 4.2,
    sold: 20,
  } as const

  it('is there as soon as all of it is sold at a profit, its Leg undecided', async () => {
    await cashOut({ count: 20, filledCount: 20 })
    const s = words(await share(closed, null))
    expect(s).toEqual(
      expect.arrayContaining(['CASHED OUT', '+$4.20', '$10.30 → $14.50']),
    )
    // The day it was sold.
    expect(s).toContain('JAN 8, 2027')
  })

  it('is there for one part sold, once the rest lost and it still made money', async () => {
    const over = { result: 'lost', payout: 12, pnl: 1.7, sold: 15 } as const
    expect(words(await share(over))).toEqual(
      expect.arrayContaining(['PARTLY CASHED OUT', '+$1.70']),
    )
  })

  it.each([
    ['part is still held', { status: 'open', result: null, sold: 4 }],
    ['all was sold at a loss', { ...closed, payout: 6, pnl: -4.3 }],
    ['all was sold for what it cost', { ...closed, payout: 10.3, pnl: 0 }],
    [
      'the sale isn’t read yet',
      { ...closed, payout: null, pnl: null, sold: null },
    ],
    [
      'the rest lost more than the sale made',
      { result: 'lost', payout: 3, pnl: -7.4, sold: 5 },
    ],
  ] as const)('isn’t while or when %s', async (_, over) => {
    expect(await share(over, null)).toBeNull()
  })

  it('isn’t when more was sold from here than Kalshi’s count has', async () => {
    await cashOut({ count: 9, filledCount: 9 })
    expect(await share({ payout: 18, pnl: 7.6, sold: 4 })).toBeNull()
  })

  it('isn’t after a cash out Kalshi’s count hasn’t caught up with', async () => {
    await cashOut()
    expect(await share({})).toBeNull()
  })
})
