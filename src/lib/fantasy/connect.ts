/**
 * Connecting a Viewer's ESPN and Sleeper, shared by the web's server
 * functions and `/api/v1` (docs/adr/0004, 0022). Server only.
 */

import { and, eq } from 'drizzle-orm'
import { z } from 'zod'
import { EspnError, bracedSwid, fanProfile } from './client'
import { loadSession, syncAccount } from './sync'
import { SleeperError, sleeperUser } from './sleeper/client'
import { syncAccount as syncSleeper } from './sleeper/sync'
import type { EspnConnection, SleeperConnection } from './read'
import type { ViewerContext } from '@/lib/viewer/context'
import { espnAccounts, fantasyLeagues, sleeperAccounts } from '@/lib/db/schema'
import { seal } from '@/lib/kalshi/vault'
import { startViewerSync } from '@/lib/live/startViewerSync'
import { reportError } from '@/lib/ops/errors'
import { sealer } from '@/lib/sealed/keys'
import { TryAgain, UserError } from '@/lib/userError'

type Ctx = Pick<ViewerContext, 'db' | 'env' | 'viewer'>

export const espnConnectInput = z.object({
  swid: z
    .string()
    .trim()
    .regex(/^\{?[0-9A-Fa-f-]{36}\}?$/, 'That isn’t a SWID.'),
  espnS2: z.string().trim().min(40).max(2000),
})

export const sleeperConnectInput = z.object({
  username: z
    .string()
    .trim()
    .min(2)
    .max(40)
    .regex(/^[\w.-]+$/, 'That isn’t a Sleeper username.'),
})

/** espn_s2 as copied is usually URL-encoded; a broken escape isn't one. */
function decodedCookie(value: string): string {
  try {
    return decodeURIComponent(value)
  } catch {
    throw new UserError(
      'That espn_s2 cookie looks cut off or mangled. Copy it again from espn.com.',
    )
  }
}

/**
 * Connect ESPN with the Viewer's session cookies: ESPN must accept them,
 * and they're sealed before they're stored (docs/adr/0004). `sure` (the
 * app) also wants ESPN to have answered: there's no adding a league by its
 * address there, so a connection that found nothing would be a dead end.
 */
export async function connectEspnAs(
  { db, env, viewer }: Ctx,
  data: z.output<typeof espnConnectInput>,
  { sure = false }: { sure?: boolean } = {},
): Promise<EspnConnection> {
  const viewerId = viewer.id
  const session = {
    swid: bracedSwid(data.swid),
    espnS2: decodedCookie(data.espnS2),
  }
  try {
    await fanProfile(session)
  } catch (error) {
    if (
      error instanceof EspnError &&
      (error.status === 401 || error.status === 403)
    ) {
      throw new UserError(
        sure
          ? 'ESPN didn’t accept that sign-in. Sign in again.'
          : 'ESPN didn’t accept these cookies. Sign in on espn.com and copy them again.',
      )
    }
    if (sure) throw new TryAgain('ESPN didn’t answer. Try again in a moment.')
    // Discovery being down shouldn't stop a connection: leagues can be
    // added by URL.
  }
  const [swid, s2] = await Promise.all([
    seal(env.ESPN_ENCRYPTION_KEY, session.swid, {
      purpose: 'espn-swid',
      viewerId,
    }),
    seal(env.ESPN_ENCRYPTION_KEY, session.espnS2, {
      purpose: 'espn-s2',
      viewerId,
    }),
  ])
  const now = new Date().toISOString()
  const row = {
    viewerId,
    swidCiphertext: swid.ciphertext,
    swidIv: swid.iv,
    s2Ciphertext: s2.ciphertext,
    s2Iv: s2.iv,
    status: 'ok' as const,
    lastError: null,
    connectedAt: now,
    syncedAt: null,
    discoveredAt: null,
  }
  // Another ESPN account starts afresh: not with the last one's leagues, nor
  // its choice about roster moves. The same one keeps both.
  const had = await loadSession(env, viewerId).catch(() => null)
  const another = had !== null && had.swid !== session.swid
  if (another) await forgetEspn({ db, viewer })
  const [kept] = await db
    .insert(espnAccounts)
    .values(row)
    .onConflictDoUpdate({ target: espnAccounts.viewerId, set: row })
    .returning({ movesEnabled: espnAccounts.movesEnabled })
  await syncAccount(env, viewerId).catch((error: unknown) =>
    reportError(env, 'espn', error, { viewerId, step: 'connect' }),
  )
  await startViewerSync(env, viewerId)
  return {
    status: 'ok',
    lastError: null,
    syncedAt: now,
    movesEnabled: kept?.movesEnabled ?? false,
  }
}

/** Forget the cookies and every Fantasy league read with them. */
export async function forgetEspn({
  db,
  viewer,
}: Pick<Ctx, 'db' | 'viewer'>): Promise<void> {
  // In one batch: a failure halfway can't leave the cookies behind.
  await db.batch([
    db
      .delete(fantasyLeagues)
      .where(
        and(
          eq(fantasyLeagues.viewerId, viewer.id),
          eq(fantasyLeagues.provider, 'espn'),
        ),
      ),
    db.delete(espnAccounts).where(eq(espnAccounts.viewerId, viewer.id)),
  ])
}

/** Connect Sleeper by username: public, so nothing secret is kept. */
export async function connectSleeperAs(
  { db, env, viewer }: Ctx,
  data: z.output<typeof sleeperConnectInput>,
): Promise<SleeperConnection> {
  const viewerId = viewer.id
  const user = await sleeperUser(data.username).catch((error: unknown) => {
    // Its "no such user" is an empty answer or a 404; anything else is its
    // own trouble, not the spelling.
    if (error instanceof SleeperError && error.status === 404) return null
    throw new TryAgain('Sleeper didn’t answer. Try again in a moment.')
  })
  if (!user?.user_id)
    throw new UserError('Sleeper has no user by that name. Check the spelling.')
  const now = new Date().toISOString()
  const row = {
    viewerId,
    username: user.username ?? data.username,
    userId: user.user_id,
    status: 'ok' as const,
    lastError: null,
    connectedAt: now,
    syncedAt: null,
    discoveredAt: null,
  }
  const s = await sealer(db, viewerId)
  const had = s.maybe(
    sleeperAccounts,
    await db
      .select({
        viewerId: sleeperAccounts.viewerId,
        userId: sleeperAccounts.userId,
      })
      .from(sleeperAccounts)
      .where(eq(sleeperAccounts.viewerId, viewerId))
      .get(),
  )
  if (had && had.userId !== row.userId) await forgetSleeper({ db, viewer })
  const stored = s.row(sleeperAccounts, row)
  await db
    .insert(sleeperAccounts)
    .values(stored)
    .onConflictDoUpdate({ target: sleeperAccounts.viewerId, set: stored })
  await syncSleeper(env, viewerId).catch((error: unknown) =>
    reportError(env, 'sleeper', error, { viewerId, step: 'connect' }),
  )
  await startViewerSync(env, viewerId)
  return {
    username: row.username,
    status: 'ok',
    lastError: null,
    syncedAt: now,
  }
}

/** Forget the Sleeper account and its leagues. */
export async function forgetSleeper({
  db,
  viewer,
}: Pick<Ctx, 'db' | 'viewer'>): Promise<void> {
  await db.batch([
    db
      .delete(fantasyLeagues)
      .where(
        and(
          eq(fantasyLeagues.viewerId, viewer.id),
          eq(fantasyLeagues.provider, 'sleeper'),
        ),
      ),
    db.delete(sleeperAccounts).where(eq(sleeperAccounts.viewerId, viewer.id)),
  ])
}
