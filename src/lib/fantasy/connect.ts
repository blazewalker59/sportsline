/**
 * Connecting a Viewer's ESPN and Sleeper, shared by the web's server
 * functions and `/api/v1` (docs/adr/0004, 0022). Server only.
 */

import { and, eq } from 'drizzle-orm'
import { z } from 'zod'
import { EspnError, bracedSwid, fanProfile } from './client'
import { readProfile } from './discovery'
import { loadSession, readSeason, syncAccount } from './sync'
import { SleeperError, sleeperUser } from './sleeper/client'
import { seasonOf } from './sports'
import { syncAccount as syncSleeper } from './sleeper/sync'
import type { EspnSession } from './client'
import type { DiscoveredLeague, EspnFound } from './discovery'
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

/** Leagues asked for before giving up on knowing. */
const PROOFS = 3

/**
 * Does ESPN take this sign-in? Its fan profile answers anyone who has the
 * SWID, signed in or not, so that proves nothing: one of their leagues
 * does, if it's private. Null when there's none to ask for, or ESPN
 * couldn't say.
 */
async function accepted(
  session: EspnSession,
  leagues: ReadonlyArray<DiscoveredLeague>,
): Promise<boolean | null> {
  let refused = false
  for (const l of leagues.slice(0, PROOFS)) {
    try {
      await readSeason(session, {
        ...l,
        season: Math.max(l.season ?? 0, seasonOf(l.sport, new Date())),
      })
      return true
    } catch (error) {
      if (!(error instanceof EspnError && error.status === 401)) return null
      refused = true
    }
  }
  return refused ? false : null
}

/**
 * Connect ESPN with the Viewer's session cookies, unless ESPN refuses
 * them; they're sealed before they're stored (docs/adr/0004). `sure` (the
 * app) also wants ESPN to have answered, and the SWID of someone signed
 * in: ESPN gives every visitor to its sign-in page a SWID, without braces,
 * and for a moment that's still there beside the new `espn_s2`.
 */
export async function connectEspnAs(
  { db, env, viewer }: Ctx,
  data: z.output<typeof espnConnectInput>,
  { sure = false }: { sure?: boolean } = {},
): Promise<EspnConnection> {
  const viewerId = viewer.id
  if (sure && !/^\{.*\}$/.test(data.swid))
    throw new UserError('ESPN hadn’t finished signing you in. Sign in again.')
  const refused = sure
    ? 'ESPN didn’t accept that sign-in. Sign in again.'
    : 'ESPN didn’t accept these cookies. Sign in on espn.com and copy them again.'
  const session = {
    swid: bracedSwid(data.swid),
    espnS2: decodedCookie(data.espnS2),
  }
  try {
    const { leagues } = readProfile(await fanProfile(session))
    if ((await accepted(session, leagues)) === false)
      throw new UserError(refused)
  } catch (error) {
    if (error instanceof UserError) throw error
    if (
      error instanceof EspnError &&
      (error.status === 401 || error.status === 403)
    ) {
      throw new UserError(refused)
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
    found: null,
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
  const after = await db
    .select({ found: espnAccounts.found })
    .from(espnAccounts)
    .where(eq(espnAccounts.viewerId, viewerId))
    .get()
  return {
    status: 'ok',
    lastError: null,
    syncedAt: now,
    movesEnabled: kept?.movesEnabled ?? false,
    profile: profileOf(after?.found),
  }
}

/** How the last look for leagues went; null before one's been kept. */
export const profileOf = (found: EspnFound | null | undefined) =>
  found?.profile ?? null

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
