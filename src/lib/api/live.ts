/**
 * `/live`: a signed-in Viewer's socket to the LiveHub (docs/adr/0001,
 * "Fan-out"). The web app signs in with its session cookie, a native
 * client with its API token (docs/adr/0013); either way the Hub gets the
 * upgrade request as it came.
 */

import { UNAUTHORIZED_HEADERS, authenticate } from './auth'
import type { CloudflareEnv } from '@/lib/db'

export async function connectLive(
  request: Request,
  env: CloudflareEnv,
): Promise<Response> {
  const auth = await authenticate(request, env)
  if (!auth.ok)
    return new Response(auth.message, {
      status: 401,
      headers: UNAUTHORIZED_HEADERS,
    })
  return env.LIVE_HUB.get(env.LIVE_HUB.idFromName('global')).fetch(request)
}
