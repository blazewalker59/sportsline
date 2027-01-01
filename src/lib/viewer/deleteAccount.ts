/**
 * Delete a Viewer's account and everything kept about them (docs/adr/0024),
 * for the web and `/api/v1` alike. The rows go first, in one batch: from
 * then on every sign-in is refused, and no sync, Alert or trade can find
 * them. Then what runs on their behalf is stopped, and Kalshi is told we're
 * done. Nothing is changed at Kalshi, ESPN or Sleeper. Server only.
 */

import { eq, inArray, or, sql } from 'drizzle-orm'
import { z } from 'zod'
import type { ViewerContext } from './context'
import { safeMessage } from '@/lib/ops/redact'
import { listedEmail } from '@/lib/auth/signUpList'
import {
  alertMarks,
  dataKeys,
  errorEvents,
  jobRuns,
  kalshiAccounts,
  lineupAlertSwitch,
  liveActivitySwitch,
  signUpList,
  user,
  verification,
} from '@/lib/db/schema'
import { appleAccess, revokeApple } from '@/lib/native/appleApps'
import { endSignIn } from '@/lib/kalshi/connect'
import { hangUp } from '@/lib/live/liveSockets'
import { SYNC_TASKS } from '@/lib/live/startViewerSync'
import { cardOf } from '@/lib/liveCard/phones'

/** Said by the caller, so nothing deletes an account by accident. */
export const deleteAccountInput = z.object({ confirm: z.literal('delete') })

export async function deleteAccount({
  db,
  env,
  viewer: { id, email },
}: Pick<ViewerContext, 'db' | 'env' | 'viewer'>): Promise<void> {
  const kalshi = await db
    .select({
      keyType: kalshiAccounts.keyType,
      keyCiphertext: kalshiAccounts.keyCiphertext,
      keyIv: kalshiAccounts.keyIv,
    })
    .from(kalshiAccounts)
    .where(eq(kalshiAccounts.viewerId, id))
    .get()
  const apple = await appleAccess(db, id)
  const listed = listedEmail(email)
  await db.batch([
    // What names a Viewer without belonging to one (no foreign key).
    db.delete(signUpList).where(eq(signUpList.key, listed ?? '')),
    db.delete(verification).where(
      or(
        // Kalshi's begun connections and a phone's sign-in code.
        sql`instr(${verification.identifier}, ${id}) > 0`,
        sql`instr(${verification.value}, ${id}) > 0`,
      ),
    ),
    db.delete(liveActivitySwitch).where(eq(liveActivitySwitch.viewerId, id)),
    db.delete(lineupAlertSwitch).where(eq(lineupAlertSwitch.viewerId, id)),
    // Keyed by Prediction, whose id begins with its Viewer's.
    db
      .delete(alertMarks)
      .where(sql`instr(${alertMarks.key}, ${`:${id}~`}) > 0`),
    db.delete(jobRuns).where(
      inArray(
        jobRuns.name,
        SYNC_TASKS.map((t) => `${t}:${id}`),
      ),
    ),
    db
      .update(errorEvents)
      .set({ context: null })
      .where(sql`instr(${errorEvents.context}, ${id}) > 0`),
    // Everything else is theirs, and goes with them.
    db.delete(user).where(eq(user.id, id)),
  ])
  // The account is gone, so nothing from here on can fail it. Each of these
  // also stops by itself once it finds nobody there.
  const stopped = await Promise.allSettled([
    env.VIEWER_SYNC.get(env.VIEWER_SYNC.idFromName(id)).forget(id),
    cardOf(env, id)?.forget(),
    hangUp(env, { viewerId: id }),
    kalshi && endSignIn(env, id, kalshi),
    apple && revokeApple(env, id, apple),
  ])
  for (const s of stopped)
    if (s.status === 'rejected')
      console.warn('[account] deleted, but not all told', safeMessage(s.reason))
  // Last, as their card's own storage is opened with it above. Without it
  // nothing of theirs can be read, wherever it's left (docs/adr/0028).
  await db.delete(dataKeys).where(eq(dataKeys.owner, id))
}
