/**
 * Whose rows get sealed, and when (docs/adr/0028). SEAL_ROWS says who:
 *
 * - unset: nobody new. Whatever is sealed still opens.
 * - `owner`: the owner's own, to try it on.
 * - `everyone`: everybody's, new people's too, and the shared markets.
 * - `undo`: everything back out, for going back to code before this.
 *
 * CLEAR_PLAIN_ROWS=yes, later and by itself, clears the plain copies set
 * aside. Time Travel still has them for its 30 days.
 *
 * A person's rows are moved by their own ViewerSync, before it syncs, so a
 * sync of theirs never runs beside it. Server only.
 */

import { and, eq, isNull, ne, notInArray, or, sql } from 'drizzle-orm'
import { SETTLED_MS, canSeal, rewrapKeys, setState, stateOf } from './keys'
import { check, clearCopies, openAll, sealAll } from './move'
import { SHARED } from './tables'
import type { RowState } from './sealer'
import type { CloudflareEnv, Database } from '@/lib/db'
import { dbFromD1 } from '@/lib/db'
import { dataKeys, user } from '@/lib/db/schema'
import { startViewerSync } from '@/lib/live/startViewerSync'
import { isAdmin } from '@/lib/ops/errors'

/**
 * Each step waits this long after the one before, so what was running then
 * has finished and no Worker still has the old state to hand: a key is made,
 * rows are sealed, and a last pass finds none left plain.
 */
const SETTLE_MS = 2 * SETTLED_MS

/** The rest waits for the next pass, so neither loop is held up long. */
const PACE = { settleMs: SETTLE_MS, budgetMs: 20_000 }

type Who = 'owner' | 'everyone' | 'undo'

function whoOf(env: Pick<CloudflareEnv, 'SEAL_ROWS'>): Who | null {
  const who = env.SEAL_ROWS?.trim()
  return who === 'owner' || who === 'everyone' || who === 'undo' ? who : null
}

/** Move a person's rows if they're due to be; a no-op once they are. */
export async function moveIfDue(
  env: Pick<
    CloudflareEnv,
    'DB' | 'SEAL_ROWS' | 'OWNER_EMAILS' | 'ADMIN_EMAILS'
  >,
  owner: string,
): Promise<void> {
  const who = whoOf(env)
  const db = dbFromD1(env.DB)
  if (!who || !canSeal(db)) return
  const held = await stateOf(db, owner)
  const state = held?.state
  if (who === 'undo') {
    if (state && state !== 'plain') await openAll(db, owner, PACE)
    return
  }
  if (state === 'sealed') return
  const person =
    owner === SHARED
      ? undefined
      : await db
          .select({
            email: user.email,
            verified: user.emailVerified,
            createdAt: user.createdAt,
          })
          .from(user)
          .where(eq(user.id, owner))
          .get()
  if (owner !== SHARED && !person) return
  if (who === 'owner' && !(person?.verified && isAdmin(env, person.email)))
    return
  // The key first, and no row until whatever is running has seen it: a
  // request that began without one couldn't open what's sealed under it.
  if (!held) return setState(db, owner, 'plain')
  if (state === 'plain' && Date.now() - Date.parse(held.since) < SETTLE_MS)
    return
  await sealAll(db, owner, {
    ...PACE,
    copies: !(await joinedSince(db, person?.createdAt)),
  })
}

/**
 * Did they join once everybody's rows were being sealed? Theirs are only
 * plain for their first minutes, so no plain copy is set aside.
 */
async function joinedSince(
  db: Database,
  createdAt: Date | undefined,
): Promise<boolean> {
  if (!createdAt) return false
  const began = await db
    .select({ at: dataKeys.createdAt })
    .from(dataKeys)
    .where(eq(dataKeys.owner, SHARED))
    .get()
  return began !== undefined && createdAt.getTime() > Date.parse(began.at)
}

/** Wake whoever is due, move the shared markets, and drop stray keys. */
export async function sweepSealing(env: CloudflareEnv): Promise<void> {
  const who = whoOf(env)
  const db = dbFromD1(env.DB)
  if (!who || !canSeal(db)) return
  // An account deleted just as its Worker stopped leaves its key behind.
  await db
    .delete(dataKeys)
    .where(
      and(
        ne(dataKeys.owner, SHARED),
        notInArray(dataKeys.owner, db.select({ id: user.id }).from(user)),
      ),
    )
  const done: RowState = who === 'undo' ? 'plain' : 'sealed'
  const due = await db
    .select({ id: user.id })
    .from(user)
    .leftJoin(dataKeys, eq(dataKeys.owner, user.id))
    .where(
      who === 'undo'
        ? ne(dataKeys.state, done)
        : or(isNull(dataKeys.state), ne(dataKeys.state, done)),
    )
    .orderBy(sql`${user.id}`)
  for (const { id } of due) await startViewerSync(env, id)
  await moveIfDue(env, SHARED)
  // The secret's been changed: the one before it can go once this is done.
  if (env.ROW_ENCRYPTION_KEY_OLD && (await rewrapKeys(db)) > 0)
    throw new Error('Some data keys are under neither secret')
  if (env.CLEAR_PLAIN_ROWS === 'yes' && who !== 'undo') await clearAll(db)
}

/** The step after everything: no plain copy is kept once all's checked. */
async function clearAll(db: Database): Promise<void> {
  const sealed = await db
    .select({ owner: dataKeys.owner })
    .from(dataKeys)
    .where(eq(dataKeys.state, 'sealed'))
  for (const { owner } of sealed) {
    const { copiesSame, copiesChanged } = await check(db, owner)
    const copies = copiesSame + copiesChanged
    if (copies > 0) await clearCopies(db, owner, copies)
  }
}
