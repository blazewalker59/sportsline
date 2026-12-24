/**
 * Whether the Viewer's Predictions show profit and loss in dollars or as a
 * percent return. Shared by the web's server function and `/api/v1`
 * (docs/adr/0013). Server only.
 */

import { eq } from 'drizzle-orm'
import type { z } from 'zod'
import type { ViewerContext } from '@/lib/viewer/context'
import { changeDisplaySchema } from '@/lib/api/schemasExtras'
import { kalshiAccounts } from '@/lib/db/schema'
import { UserError } from '@/lib/userError'

export const changeDisplayInput = changeDisplaySchema

/** Save it; it's kept with the Kalshi link, so there must be one. */
export async function setChangeDisplayAs(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  { changeDisplay }: z.output<typeof changeDisplayInput>,
): Promise<z.output<typeof changeDisplaySchema>> {
  const saved = await db
    .update(kalshiAccounts)
    .set({ changeDisplay })
    .where(eq(kalshiAccounts.viewerId, viewer.id))
    .returning({ changeDisplay: kalshiAccounts.changeDisplay })
  if (saved.length === 0)
    throw new UserError('Link Kalshi in the web app first.')
  return saved[0]
}
