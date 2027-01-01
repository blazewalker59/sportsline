/**
 * A D1 binding over Bun's SQLite that counts round trips: statements sent
 * without waiting for one another go in one trip, as they do to D1. What a
 * read costs a Viewer is mostly trips (tens of ms each), not rows. Bun only.
 */

import type { sqliteDb } from './sqliteDb'

type BunSqlite = Awaited<ReturnType<typeof sqliteDb>>['sqlite']

export function countingD1(sqlite: BunSqlite) {
  const stats = { trips: 0, statements: 0, widest: 0 }
  let waiting: Array<() => void> = []
  /** Join the trip about to leave, or start one. */
  const trip = () =>
    new Promise<void>((resolve) => {
      if (waiting.length === 0)
        setTimeout(() => {
          const sent = waiting
          waiting = []
          stats.trips++
          stats.widest = Math.max(stats.widest, sent.length)
          for (const go of sent) go()
        })
      waiting.push(resolve)
      stats.statements++
    })
  const prepare = (sql: string) => {
    const bound = (params: Array<never>) => ({
      /** In a batch, which is one trip however many it has. */
      now: () => ({
        success: true,
        results: sqlite.prepare(sql).all(...params),
      }),
      raw: async () => {
        await trip()
        return sqlite.prepare(sql).values(...params)
      },
      all: async () => {
        await trip()
        return { success: true, results: sqlite.prepare(sql).all(...params) }
      },
    })
    return { bind: (...params: Array<never>) => bound(params), ...bound([]) }
  }
  const batch = async (list: Array<{ now: () => unknown }>) => {
    await trip()
    return list.map((s) => s.now())
  }
  return {
    d1: { prepare, batch } as unknown as D1Database,
    stats,
    reset: () => Object.assign(stats, { trips: 0, statements: 0, widest: 0 }),
  }
}
