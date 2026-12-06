/**
 * Who is asking, for `/api/v1` and `/live` (docs/adr/0013): a Viewer's API
 * token as `Authorization: Bearer sl_…` (docs/adr/0007), the way a native
 * client signs in, or else the web app's session cookie. A request that
 * sends an Authorization header is judged by it alone: a bad token is a
 * 401, never a fall back to whatever cookie came along.
 */

import { eq } from 'drizzle-orm'
import type { Caller } from '@/lib/agents/tokens'
import type { CloudflareEnv } from '@/lib/db'
import type { ViewerProfile } from '@/lib/viewer/session'
import { bearerToken, verifyToken } from '@/lib/agents/tokens'
import { getAuth } from '@/lib/auth/server'
import { dbFromD1 } from '@/lib/db'
import { user } from '@/lib/db/schema'

export type Authenticated =
  | { ok: true; viewer: ViewerProfile; via: 'token'; caller: Caller }
  | { ok: true; viewer: ViewerProfile; via: 'session' }
  | { ok: false; message: string }

export async function authenticate(
  request: Request,
  env: CloudflareEnv,
): Promise<Authenticated> {
  const header = request.headers.get('authorization')?.trim()
  if (header) {
    const token = bearerToken(header)
    const db = dbFromD1(env.DB)
    const caller = token ? await verifyToken(db, token) : null
    if (!caller) return { ok: false, message: 'Unknown or revoked API token' }
    const row = await db
      .select({
        id: user.id,
        name: user.name,
        image: user.image,
        email: user.email,
      })
      .from(user)
      .where(eq(user.id, caller.viewerId))
      .get()
    if (!row) return { ok: false, message: 'Unknown or revoked API token' }
    return { ok: true, viewer: row, via: 'token', caller }
  }
  const session = await getAuth(
    env,
    new URL(request.url).origin,
  ).api.getSession({ headers: request.headers })
  if (!session?.user) return { ok: false, message: 'Sign in required' }
  return {
    ok: true,
    via: 'session',
    viewer: {
      id: session.user.id,
      name: session.user.name,
      image: session.user.image ?? null,
      email: session.user.email,
    },
  }
}

/** The answer to an unauthenticated request: 401, naming the scheme. */
export const UNAUTHORIZED_HEADERS = {
  'www-authenticate': 'Bearer realm="sportsline"',
}
