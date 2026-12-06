/**
 * The Timeline's catch-up cursor (docs/adr/0013, "Catch-up"): the newest
 * change-log `seq`. Server-only.
 */

import { max } from 'drizzle-orm'
import type { Database } from '@/lib/db'
import { timelineChanges } from '@/lib/db/schema'

/** The newest cursor: a page read now holds everything up to it. */
export async function currentCursor(db: Database): Promise<number> {
  const row = await db
    .select({ seq: max(timelineChanges.seq) })
    .from(timelineChanges)
    .get()
  return row?.seq ?? 0
}
