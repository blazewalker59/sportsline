/**
 * Catch-up (docs/adr/0013, "Catch-up"): what changed on the Timeline after
 * a cursor, from the change log LiveGames write beside each change
 * (timeline_changes). A client reads a page (which carries the cursor it
 * was read at), connects `/live` (whose events carry theirs), and after
 * connecting or reconnecting asks for the changes since the highest it
 * has: nothing between reading and connecting, or while offline, is lost.
 * Server-only.
 */

import { and, eq, gt, min } from 'drizzle-orm'
import { z } from 'zod'
import { SPORTS_DAY, readGameSummaries, readItems } from './read'
import { resolveScope } from './scopes'
import { readStakeIndex, viewerFollowsOf, withGameStakes } from './stakesRead'
import { itemStakes } from './stakes'
import type { timelineChangesSchema } from '@/lib/api/schemas'
import type { ViewerContext } from '@/lib/viewer/context'
import type { TimelineFilter } from '@/lib/model/timeline'
import { timelineChanges } from '@/lib/db/schema'
import { coversEvent } from '@/lib/model/timeline'
import { parseTimelineScope } from '@/lib/model/scope'

export type TimelineChanges = z.output<typeof timelineChangesSchema>
type Change = TimelineChanges['changes'][number]

/** Changes looked at per answer, by default and at most. */
const PAGE = 500
const MAX_PAGE = 1000

export const timelineChangesInput = z
  .object({
    /** The highest cursor the client has: a page's, or a `/live` event's. */
    since: z.coerce.number().int().min(0),
    /** As on `/timeline`; without, every change (as the web's socket). */
    scope: z
      .string()
      .max(220)
      .refine((s) => parseTimelineScope(s) !== undefined, 'Unknown scope')
      .optional(),
    includeRoutine: z.boolean().optional(),
    /** Only this Sports Day's items and Games. */
    sportsDay: SPORTS_DAY.optional(),
    limit: z.coerce.number().int().min(1).max(MAX_PAGE).default(PAGE),
  })
  .meta({ id: 'TimelineChangesInput' })

/**
 * The changes after `since`, in order: each item or Game as it stands now,
 * once (its latest change in this answer), kept only if the filter covers
 * it. `cursor` moves past every change looked at, kept or not.
 */
export async function readTimelineChanges(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  data: z.output<typeof timelineChangesInput>,
): Promise<TimelineChanges> {
  const t = timelineChanges
  const [rows, floor] = await Promise.all([
    db
      .select()
      .from(t)
      .where(
        and(
          gt(t.seq, data.since),
          data.sportsDay ? eq(t.sportsDay, data.sportsDay) : undefined,
        ),
      )
      .orderBy(t.seq)
      .limit(data.limit + 1),
    db
      .select({ seq: min(t.seq) })
      .from(t)
      .get(),
  ])
  // Changes before the oldest kept were pruned: one may be missing. An
  // empty log after a non-zero cursor (everything pruned) is the same.
  const oldest = floor?.seq ?? null
  if (data.since > 0 && (oldest === null || data.since < oldest - 1))
    return { changes: [], cursor: data.since, more: false, reset: true }

  const page = rows.slice(0, data.limit)
  const more = rows.length > data.limit
  const cursor = page.at(-1)?.seq ?? data.since

  // Each item or Game once, at its latest change here.
  const latest = new Map<string, (typeof page)[number]>()
  for (const r of page)
    latest.set(`${r.kind === 'game' ? 'game' : 'item'}:${r.targetId}`, r)
  const kept = [...latest.values()].sort((a, b) => a.seq - b.seq)
  const [items, games] = await Promise.all([
    readItems(
      db,
      kept.flatMap((r) => (r.kind === 'upsert' ? [r.targetId] : [])),
    ),
    readGameSummaries(
      db,
      kept.flatMap((r) => (r.kind === 'game' ? [r.targetId] : [])),
    ),
  ])
  // Each as this Viewer sees it: with its Stakes (none to read: none).
  const [index, viewerFollows] =
    items.length + games.length > 0
      ? await Promise.all([
          readStakeIndex({ db, viewer }),
          games.length > 0 ? viewerFollowsOf({ db, viewer }) : [],
        ])
      : [null, []]
  const itemBy = new Map(
    items.map((i) => [i.id, { ...i, stakes: index && itemStakes(i, index) }]),
  )
  const gameBy = new Map(
    (index ? withGameStakes(games, index, viewerFollows) : games).map((g) => [
      g.id,
      g,
    ]),
  )
  const changes = kept.flatMap((r): Array<Change> => {
    if (r.kind === 'remove')
      return [{ type: 'remove', seq: r.seq, id: r.targetId, gameId: r.gameId }]
    if (r.kind === 'game') {
      const game = gameBy.get(r.targetId)
      return game ? [{ type: 'game', seq: r.seq, game }] : []
    }
    // Gone since: its removal is a later change, past this answer.
    const item = itemBy.get(r.targetId)
    return item ? [{ type: 'upsert', seq: r.seq, item }] : []
  })

  const filter = await changesFilter({ db, viewer }, data)
  return {
    changes: filter ? changes.filter((c) => coversEvent(c, filter)) : changes,
    cursor,
    more,
    reset: false,
  }
}

/** What the client's Timeline covers, as `/live` would filter; null: all. */
async function changesFilter(
  reader: Pick<ViewerContext, 'db' | 'viewer'>,
  data: z.output<typeof timelineChangesInput>,
): Promise<TimelineFilter | null> {
  const scope = data.scope ? parseTimelineScope(data.scope) : undefined
  if (!scope) return null
  const { follows } = await resolveScope(reader, scope)
  return { follows: [...follows], includeRoutine: data.includeRoutine }
}
