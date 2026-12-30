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
  // Whose socket it is, so it can be closed when they sign out; anything
  // the client said about that is replaced.
  const url = new URL(request.url)
  url.searchParams.set('viewer', auth.viewer.id)
  url.searchParams.delete('token')
  if (auth.via === 'token') url.searchParams.set('token', auth.caller.tokenId)
  return env.LIVE_HUB.get(env.LIVE_HUB.idFromName('global')).fetch(
    new Request(url, request),
  )
}
