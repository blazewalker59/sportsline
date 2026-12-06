/**
 * Setting the Viewer's own Reaction on a Play: a plain function shared by
 * the web app's server function (./server.ts) and `/api/v1` (docs/adr/0013,
 * "Actions from native"). Server only.
 */

import { and, eq } from 'drizzle-orm'
import { z } from 'zod'
import { REACTIONS } from './model'
import type { ViewerContext } from '@/lib/viewer/context'
import { reactions, timelineItems } from '@/lib/db/schema'
import { UserError } from '@/lib/userError'

export const reactionInput = z
  .object({
    itemId: z.string().min(1).max(200),
    emoji: z.enum(REACTIONS).nullable(),
  })
  .meta({ id: 'SetReactionInput' })

/** React to a Play (replacing an earlier Reaction), or clear it with null. */
export async function setReaction(
  { db, viewer }: ViewerContext,
  data: z.output<typeof reactionInput>,
): Promise<void> {
  if (data.emoji === null) {
    await db
      .delete(reactions)
      .where(
        and(
          eq(reactions.itemId, data.itemId),
          eq(reactions.viewerId, viewer.id),
        ),
      )
    return
  }
  // Only to an item on the Timeline (the foreign key would refuse
  // anything else, less helpfully).
  const item = await db
    .select({ id: timelineItems.id })
    .from(timelineItems)
    .where(eq(timelineItems.id, data.itemId))
    .get()
  if (!item) throw new UserError('No such Play', 404)
  await db
    .insert(reactions)
    .values({
      itemId: data.itemId,
      viewerId: viewer.id,
      emoji: data.emoji,
      createdAt: new Date().toISOString(),
    })
    .onConflictDoUpdate({
      target: [reactions.itemId, reactions.viewerId],
      set: { emoji: data.emoji },
    })
}
