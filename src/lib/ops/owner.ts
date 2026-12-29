/**
 * Whose the admin screen is (docs/adr/0018): someone signed in on the web
 * whose verified email is in ADMIN_EMAILS. Server only, and kept apart from
 * the middleware (./access), so the browser's bundle never pulls in auth or
 * the database.
 */

import { isAdmin } from './errors'
import type { CloudflareEnv } from '@/lib/db'
import { getAuth } from '@/lib/auth/server'
import { serverRequestContext } from '@/lib/db'

function isOwner(
  env: Pick<CloudflareEnv, 'ADMIN_EMAILS'>,
  user: { email: string; emailVerified: boolean } | null | undefined,
): boolean {
  return user?.emailVerified === true && isAdmin(env, user.email)
}

/**
 * Is this request the owner's? By its session cookie alone (an API token is
 * never looked at), read from D1 rather than the five-minute cookie cache,
 * so a session that's been ended is out at once.
 */
export async function ownerAsking(): Promise<boolean> {
  const store = serverRequestContext.getStore()
  if (!store) return false
  const session = await getAuth(store.env).api.getSession({
    headers: store.headers,
    query: { disableCookieCache: true },
  })
  return isOwner(store.env, session?.user)
}
