/**
 * The Viewer's Alert levels (CONTEXT.md, "Alert level") as plain functions
 * of (Viewer, validated input), so the server functions (./server) and
 * `/api/v1/alerts` (src/lib/api/entityRoutes.ts) run the same code
 * (docs/adr/0013). Server-only.
 */

import { eq } from 'drizzle-orm'
import { DEFAULT_LEVELS } from './alerts'
import type { z } from 'zod'
import type { AlertLevels } from './alerts'
import type { ViewerContext } from '@/lib/viewer/context'
import { alertLevelsSchema } from '@/lib/api/entitySchemas'
import { alertSettings } from '@/lib/db/schema'

/** What a change of levels takes: all three, as the Alerts screen sends. */
export const alertLevelsInput = alertLevelsSchema

/** The Viewer's level for each source (the defaults until changed). */
export async function readAlertLevels({
  db,
  viewer,
}: Pick<ViewerContext, 'db' | 'viewer'>): Promise<AlertLevels> {
  const row = await db
    .select()
    .from(alertSettings)
    .where(eq(alertSettings.viewerId, viewer.id))
    .get()
  return row
    ? {
        following: row.following,
        predictions: row.predictions,
        fantasy: row.fantasy,
      }
    : DEFAULT_LEVELS
}

/** Keep the Viewer's levels; answers them as kept. */
export async function saveAlertLevels(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  data: z.output<typeof alertLevelsInput>,
): Promise<AlertLevels> {
  await db
    .insert(alertSettings)
    .values({ viewerId: viewer.id, ...data })
    .onConflictDoUpdate({ target: alertSettings.viewerId, set: data })
  return data
}
