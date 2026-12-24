/**
 * Page cursors for lists read newest first (the Timeline, a Player's Plays,
 * the Viewer's Reactions). Several rows can share a time, so a cursor is the
 * last row's whole place in the order, `<time>~<tie-break>~…`, and the next
 * page starts right after it. Clients pass it back as they got it.
 *
 * A cursor used to be the time alone, which skipped the rest of that time's
 * rows at a page's end. Clients still holding one (an open web page, a
 * request from the Mac app under way) are read as before: strictly older.
 */

import { and, desc, lt, lte, sql } from 'drizzle-orm'
import type { SQL } from 'drizzle-orm'
import type { SQLiteColumn } from 'drizzle-orm/sqlite-core'
import { reactions, timelineItems } from '@/lib/db/schema'

const SEPARATOR = '~'
/** The longest cursor taken: a time, a sequence and an item's id. */
export const MAX_CURSOR = 400

/** An order: a time, then columns that together leave no ties. */
export interface PageOrder {
  time: SQLiteColumn
  ties: ReadonlyArray<SQLiteColumn>
}

/** Timeline items: by time, then place in their Game, then id. */
export const ITEM_ORDER: PageOrder = {
  time: timelineItems.occurredAt,
  ties: [timelineItems.sequence, timelineItems.id],
}

/** One Viewer's Reactions: by time, then the item reacted to. */
export const REACTION_ORDER: PageOrder = {
  time: reactions.createdAt,
  ties: [reactions.itemId],
}

export function newestFirst({ time, ties }: PageOrder): Array<SQL> {
  return [desc(time), ...ties.map((column) => desc(column))]
}

/** The cursor after a row, from its values in the order's columns. */
export function cursorAfter(
  ...values: [time: string, ...ties: Array<string | number>]
): string {
  return values.join(SEPARATOR)
}

/** The rows after `cursor` in this order (undefined: from the start). */
export function afterCursor(
  { time, ties }: PageOrder,
  cursor: string | undefined,
): SQL | undefined {
  if (!cursor) return undefined
  // An item's id may hold the separator itself, so the last part is the rest.
  const [at, ...parts] = cursor.split(SEPARATOR)
  const last = ties.length - 1
  const values: Array<string | number> = [
    ...parts.slice(0, last),
    parts.slice(last).join(SEPARATOR),
  ].map((part, i) => (ties[i].dataType === 'number' ? Number(part) : part))
  const whole =
    parts.length >= ties.length &&
    values.every((v) => v !== '' && !Number.isNaN(v))
  if (!whole) return lt(time, at)
  const columns = sql.join([time, ...ties], sql`, `)
  const place = sql.join(
    [at, ...values].map((v) => sql`${v}`),
    sql`, `,
  )
  // The first condition is what the index on time answers.
  return and(lte(time, at), sql`(${columns}) < (${place})`)
}
