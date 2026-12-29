/**
 * Which won Predictions have an image to share, against the real migrations
 * on Bun's in-memory SQLite: only when nothing was sold, and that's known.
 * Bun only.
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

  const share = async (over: Partial<typeof predictions.$inferInsert>) => {
    const row = {
      id: 'p1',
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
      predictionId: 'p1',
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
      result: row.result === 'won' ? 'yes' : 'no',
      updatedAt: AT,
    })
    const d = await readPredictionDetail(ctx, { id: 'p1', window: 'life' })
    return d!.share
  }

  it('is there for a win held to the end', async () => {
    expect(await share({})).not.toBeNull()
  })

  it.each([
    ['some was sold', { sold: 4 }],
    ['it isn’t known whether any was', { sold: null }],
    ['its profit isn’t in', { pnl: null }],
    ['it lost', { result: 'lost', payout: 0, pnl: -10 }],
  ] as const)('isn’t when %s', async (_, over) => {
    expect(await share(over)).toBeNull()
  })

  it('isn’t after a cash out Kalshi’s count hasn’t caught up with', async () => {
    await ctx.db.insert(cashOuts).values({
      id: 'c1',
      viewerId: 'u1',
      predictionId: 'p1',
      marketTicker: 'KX-1',
      title: 'x',
      kind: 'single',
      side: 'yes',
      count: 4,
      method: 'order',
      status: 'filled',
      createdAt: AT,
      updatedAt: AT,
    } as never)
    expect(await share({})).toBeNull()
  })
})
