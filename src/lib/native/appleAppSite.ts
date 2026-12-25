/**
 * `/.well-known/apple-app-site-association`: names the iPhone apps that may
 * receive our sign-in redirect (docs/adr/0013, "Phone sign-in"). Apple's
 * servers fetch it, without redirects, and iPhones ask Apple.
 */

import type { CloudflareEnv } from '@/lib/db'

export const APPLE_APP_SITE_PATH = '/.well-known/apple-app-site-association'

/** `<Team ID>.<bundle id>`. */
const APP_ID = /^[A-Z0-9]{10}\.[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+$/

/**
 * The association for IOS_APP_IDS (comma-separated). A 404 until it's set,
 * or if any of it is malformed: Apple caches what it's told, so a typo
 * should be told nothing.
 */
export function serveAppleAppSite(
  env: Pick<CloudflareEnv, 'IOS_APP_IDS'>,
): Response {
  const apps = (env.IOS_APP_IDS ?? '')
    .split(',')
    .map((id) => id.trim())
    .filter(Boolean)
  if (apps.length === 0 || !apps.every((id) => APP_ID.test(id)))
    return new Response('Not found', { status: 404 })
  return new Response(JSON.stringify({ webcredentials: { apps } }), {
    headers: {
      'content-type': 'application/json',
      'cache-control': 'public, max-age=3600',
    },
  })
}
