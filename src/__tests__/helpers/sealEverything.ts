/**
 * `bun run test:sealed`: the whole suite again with every row sealed
 * (docs/adr/0028). Just before the app reads or writes anybody's rows, all
 * that a test has put there is sealed, so a place that forgets to open a row,
 * or looks for one by its plain id, fails the test it already had.
 */

import { vi } from 'vitest'
import type * as keys from '@/lib/sealed/keys'
import type { Database } from '@/lib/db'

const SECRET = Buffer.alloc(32, 9).toString('base64')

vi.mock('@/lib/sealed/keys', async (original) => {
  const actual = await original<typeof keys>()
  let busy = false
  return {
    ...actual,
    sealer: async (db: Database, who: Parameters<typeof actual.sealer>[1]) => {
      const client = (db as unknown as { $client?: object }).$client
      // A made-up stand-in for D1 has no rows to seal.
      if (!client || busy || typeof db.batch !== 'function')
        return actual.sealer(db, who)
      busy = true
      try {
        const { sealAll } = await import('@/lib/sealed/move')
        const { user } = await import('@/lib/db/schema')
        actual.registerSealing({
          DB: client as D1Database,
          ROW_ENCRYPTION_KEY: SECRET,
        })
        const people = await db.select({ id: user.id }).from(user)
        for (const owner of ['*', ...people.map((p) => p.id)])
          await sealAll(db, owner)
      } finally {
        busy = false
      }
      return actual.sealer(db, who)
    },
  }
})
