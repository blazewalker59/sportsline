/**
 * For a test that looks in the tables itself: every row back as the app
 * wrote it, when the suite runs with them sealed (`bun run test:sealed`).
 * Does nothing otherwise.
 */

import { AsyncLocalStorage } from 'node:async_hooks'
import type { Database } from '@/lib/db'

const moving = new AsyncLocalStorage<true>()
let last: Promise<unknown> = Promise.resolve()

/** One move of a test's rows at a time; whoever reads waits for it. */
export const sealing = {
  /** Within a move: its own reads don't seal the rows first. */
  within: () => moving.getStore() === true,
  next<T>(run: () => Promise<T>): Promise<T> {
    const mine = last.then(() => moving.run(true, run))
    last = mine.catch(() => undefined)
    return mine
  },
}

export async function asWritten(db: unknown): Promise<void> {
  if (!process.env.SEALED_ROWS) return
  const { openAll } = await import('@/lib/sealed/move')
  const { dataKeys } = await import('@/lib/db/schema')
  await sealing.next(async () => {
    const rows = await (db as Database).select().from(dataKeys)
    for (const { owner } of rows) await openAll(db as Database, owner)
  })
}
