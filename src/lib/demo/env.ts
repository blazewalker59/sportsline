/**
 * What the demo is given to work with (docs/adr/0027): its own database,
 * its own LiveHub, and none of the Worker's secrets. Code running for a
 * demo sign-in has no key, no token and nobody else's rows to use, whatever
 * it tries.
 */

import type { CloudflareEnv } from '@/lib/db'

const DEMO_TOKEN = /^Bearer\s+sl_demo_[\w-]{43}$/i

export const isDemoToken = (authorization: string | null): boolean =>
  DEMO_TOKEN.test(authorization?.trim() ?? '')

/** `<user name>:<SHA-256 of the password>`, or null: no demo. */
export function demoSignIn(
  env: CloudflareEnv,
): { username: string; passwordHash: string } | null {
  const m = /^([\w.-]+):([0-9a-f]{64})$/.exec(env.DEMO_SIGN_IN?.trim() ?? '')
  return m && { username: m[1], passwordHash: m[2] }
}

export const demoOffered = (env: CloudflareEnv): boolean =>
  Boolean(env.DEMO_DB) && demoSignIn(env) !== null

export function demoEnv(env: CloudflareEnv): CloudflareEnv | null {
  if (!env.DEMO_DB || !demoSignIn(env)) return null
  const hub = env.LIVE_HUB
  // Nothing syncs for the demo; its requests are counted all together.
  const viewerSync = {
    start: () => Promise.resolve(),
    forget: () => Promise.resolve(),
    hitRefresh: () => Promise.resolve(0),
    hitRate: async () => {
      if (!env.DEMO_LIMIT) return 0
      const { success } = await env.DEMO_LIMIT.limit({ key: 'demo' })
      return success ? 0 : 60
    },
  }
  const only = (stub: object) => ({
    idFromName: (name: string) => name,
    get: () => stub,
  })
  // Listed one by one, so a binding or secret added later isn't in it.
  return {
    DB: env.DEMO_DB,
    LIVE_HUB: {
      idFromName: () => hub.idFromName('demo'),
      get: (id: DurableObjectId) => hub.get(id),
    },
    VIEWER_SYNC: only(viewerSync),
    LIVE_GAME: only({ refresh: () => Promise.resolve(false) }),
    KALSHI_SIGN_IN: env.KALSHI_SIGN_IN,
    BIG_NIGHT_SPORTS: env.BIG_NIGHT_SPORTS,
  } as unknown as CloudflareEnv
}
