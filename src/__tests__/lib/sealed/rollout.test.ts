/**
 * Turning sealing on and off as the owner would, by SEAL_ROWS
 * (docs/adr/0028): a step at a time, with nothing lost. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { eq } from 'drizzle-orm'
import {
  MARKET,
  SAYS,
  SECRET,
  browse,
  people,
} from '../../helpers/madeUpPeople'
import { isBun } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv, Database } from '@/lib/db'
import * as t from '@/lib/db/schema'
import { registerSealing, sealer, stateOf } from '@/lib/sealed/keys'
import { moveIfDue, sweepSealing } from '@/lib/sealed/rollout'
import { SHARED } from '@/lib/sealed/tables'

const state = vi.hoisted(() => ({ db: null as unknown }))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))

const MINUTE = 60_000

describe.skipIf(!isBun || process.env.SEALED_ROWS)('rolling it out', () => {
  let db: Database
  let env: CloudflareEnv

  /** The Scheduler's sweep, waking each person's ViewerSync as it does. */
  const sweep = async (times = 1) => {
    for (let i = 0; i < times; i++) {
      vi.setSystemTime(Date.now() + 5 * MINUTE)
      registerSealing(env)
      await sweepSealing(env)
    }
  }
  const stateFor = async (owner: string) => (await stateOf(db, owner))?.state
  const title = async (owner: string) => {
    const s = await sealer(db, owner)
    const row = await db
      .select()
      .from(t.predictions)
      .where(s.is(t.predictions.id, `${owner}~${MARKET}`))
      .get()
    return s.maybe(t.predictions, row)?.title
  }

  beforeEach(async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date('2027-01-02T12:00:00Z'))
    const made = await people()
    db = made.db
    state.db = db
    env = {
      DB: made.sqlite,
      ROW_ENCRYPTION_KEY: SECRET,
      OWNER_EMAILS: 'ann@example.invalid',
      VIEWER_SYNC: {
        idFromName: (id: string) => id,
        get: (id: string) => ({
          start: () => moveIfDue(env, id),
          forget: () => Promise.resolve(),
        }),
      },
      LIVE_HUB: {
        idFromName: (id: string) => id,
        get: () => ({ hangUp: () => Promise.resolve() }),
      },
    } as unknown as CloudflareEnv
  })
  afterEach(() => vi.useRealTimers())

  it('does nothing until it’s switched on', async () => {
    const before = await browse(db)
    await sweep(3)
    expect(await browse(db)).toBe(before)
  })

  it('makes a key first, then seals, then finds none left plain', async () => {
    env.SEAL_ROWS = 'everyone'
    await sweep()
    expect(await stateFor('ann')).toBe('plain')
    expect(await browse(db)).toMatch(SAYS)
    await sweep()
    expect(await stateFor('ann')).toBe('moving')
    expect(await browse(db)).not.toMatch(SAYS)
    await sweep()
    for (const owner of ['ann', 'bob', SHARED])
      expect(await stateFor(owner)).toBe('sealed')
    expect(await title('bob')).toBe('Harbor City wins')
  })

  it('seals the owner’s alone to begin with', async () => {
    env.SEAL_ROWS = 'owner'
    await sweep(3)
    expect(await stateFor('ann')).toBe('sealed')
    expect(await stateFor('bob')).toBeUndefined()
    expect(await stateFor(SHARED)).toBeUndefined()
    expect(await title('ann')).toBe('Harbor City wins')
    expect(await title('bob')).toBe('Harbor City wins')
  })

  it('comes back out whole, even stopped partway', async () => {
    const before = (await browse(db)).split('\n').map((l) => l.length)
    env.SEAL_ROWS = 'everyone'
    await sweep(3)
    env.SEAL_ROWS = 'undo'
    await sweep()
    expect(await stateFor('ann')).toBe('opening')
    await sweep()
    for (const owner of ['ann', 'bob', SHARED])
      expect(await stateFor(owner)).toBe('plain')
    const after = await browse(db, ['plain_rows', 'data_keys'])
    expect(after).not.toMatch(/[sm]1\./)
    expect(after).toMatch(SAYS)
    expect(before.length).toBeGreaterThan(0)
  })

  it('sets no plain copy aside for somebody who joins later', async () => {
    env.SEAL_ROWS = 'everyone'
    await sweep(3)
    await db.insert(t.user).values({
      id: 'cat',
      name: 'cat',
      email: 'cat@example.invalid',
      createdAt: new Date(),
    })
    await db.insert(t.sleeperAccounts).values({
      viewerId: 'cat',
      username: 'madeupcat',
      userId: '42',
      status: 'ok',
      connectedAt: 'x',
    } as never)
    await sweep(3)
    expect(await stateFor('cat')).toBe('sealed')
    expect(await browse(db, [])).not.toContain('madeupcat')
  })

  it('looks for a key once a minute, whether or not there is one', async () => {
    registerSealing(env)
    const reads = vi.spyOn(db, 'select')
    await sealer(db, 'bob')
    await sealer(db, 'bob')
    expect(reads).toHaveBeenCalledTimes(1)
    vi.setSystemTime(Date.now() + MINUTE)
    await sealer(db, 'bob')
    expect(reads).toHaveBeenCalledTimes(2)
  })

  it('opens what’s sealed with what was remembered from before', async () => {
    env.SEAL_ROWS = 'owner'
    await sweep()
    vi.setSystemTime(Date.now() + 5 * MINUTE)
    // Remembered just before the first row moves: a key, and rows all plain.
    const before = await sealer(db, 'ann')
    await sweepSealing(env)
    expect(await stateFor('ann')).toBe('moving')
    const row = await db
      .select()
      .from(t.predictions)
      .where(before.is(t.predictions.id, `ann~${MARKET}`))
      .get()
    expect(before.maybe(t.predictions, row)?.title).toBe('Harbor City wins')
  })

  it('keeps the Record in the order it was', async () => {
    const { readPredictionRecord } = await import('@/lib/kalshi/read')
    const record = async () =>
      (await readPredictionRecord({ db, viewer: { id: 'ann' } as never })).map(
        (r) => r.title,
      )
    await db.insert(t.predictions).values(
      ['KXM-D', 'KXM-A', 'KXM-C', 'KXM-B', 'KXM-E'].map((ticker) => ({
        id: `ann~${ticker}`,
        viewerId: 'ann',
        marketTicker: ticker,
        kind: 'single' as const,
        side: 'yes' as const,
        title: ticker,
        contracts: 1,
        cost: 0.5,
        status: 'settled' as const,
        openedAt: 'x',
        updatedAt: 'x',
      })),
    )
    const before = await record()
    env.SEAL_ROWS = 'everyone'
    await sweep(3)
    expect(await stateFor('ann')).toBe('sealed')
    expect(await record()).toEqual(before)
  })

  it('changes the secret without touching a row', async () => {
    env.SEAL_ROWS = 'everyone'
    await sweep(3)
    const rows = await browse(db, ['plain_rows', 'data_keys'])
    env.ROW_ENCRYPTION_KEY_OLD = SECRET
    env.ROW_ENCRYPTION_KEY = Buffer.alloc(32, 3).toString('base64')
    registerSealing(env)
    expect(await title('ann')).toBe('Harbor City wins')
    await sweep()
    delete env.ROW_ENCRYPTION_KEY_OLD
    registerSealing(env)
    expect(await title('ann')).toBe('Harbor City wins')
    expect(await browse(db, ['plain_rows', 'data_keys'])).toBe(rows)
  })

  it('clears the plain copies only when told to', async () => {
    env.SEAL_ROWS = 'everyone'
    await sweep(4)
    expect(await browse(db, [])).toMatch(SAYS)
    env.CLEAR_PLAIN_ROWS = 'yes'
    await sweep()
    expect(await browse(db, [])).not.toMatch(SAYS)
    expect(await title('ann')).toBe('Harbor City wins')
  })

  it('without the secret: nothing opens, and nothing is written plain', async () => {
    env.SEAL_ROWS = 'everyone'
    await sweep(3)
    delete env.ROW_ENCRYPTION_KEY
    registerSealing(env)
    await expect(sealer(db, 'ann')).rejects.toThrow('missing')
  })

  it('deletes an account whole, its key too, and nobody else’s', async () => {
    env.SEAL_ROWS = 'everyone'
    await sweep(3)
    const { deleteAccount } = await import('@/lib/viewer/deleteAccount')
    await deleteAccount({
      db,
      env,
      viewer: { id: 'ann', email: 'ann@example.invalid' } as never,
    })
    expect(await browse(db, [])).not.toMatch(/\bann\b/)
    expect(await title('bob')).toBe('Harbor City wins')
    // One left behind by a Worker that stopped halfway goes at the next sweep.
    await db
      .update(t.dataKeys)
      .set({ owner: 'ann' })
      .where(eq(t.dataKeys.owner, 'bob'))
    await sweep()
    expect(await stateFor('ann')).toBeUndefined()
  })
})
