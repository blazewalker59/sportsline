/**
 * Same-origin copies of team and league logos, so a Play can be drawn into
 * a shareable image (a canvas only reads cross-origin images served with
 * CORS, which NHL.com's logos are not), and of the logos and headshots the
 * Mac app shows (native/src/media). Only the image hosts we use. The
 * upstream's ETag and Last-Modified pass through, and a matching
 * If-None-Match gets a 304, so the app can revalidate its disk cache.
 */

export const LOGO_PATH = '/logo'

const ALLOWED_HOSTS = new Set([
  'a.espncdn.com',
  'www.mlbstatic.com',
  // MLB headshots.
  'img.mlbstatic.com',
  'assets.nhle.com',
  // Sleeper fantasy team avatars.
  'sleepercdn.com',
])
const MAX_AGE = 7 * 24 * 60 * 60

/** The same-origin URL for a logo, or the original when it can't be proxied. */
export function proxiedLogo(url: string | null): string | null {
  if (!url) return url
  try {
    return ALLOWED_HOSTS.has(new URL(url).hostname)
      ? `${LOGO_PATH}?u=${encodeURIComponent(url)}`
      : url
  } catch {
    return url
  }
}

/** Whether an If-None-Match header names `etag` (weak or strong, or `*`). */
function matches(ifNoneMatch: string | null, etag: string): boolean {
  if (!ifNoneMatch) return false
  const bare = (tag: string) => tag.trim().replace(/^W\//, '')
  return ifNoneMatch
    .split(',')
    .some((tag) => tag.trim() === '*' || bare(tag) === bare(etag))
}

const MAX_REDIRECTS = 3

function allowed(url: URL): boolean {
  return url.protocol === 'https:' && ALLOWED_HOSTS.has(url.hostname)
}

/**
 * Fetch an allowed URL, following a redirect only to another allowed one
 * (each hop checked, at most MAX_REDIRECTS), so an upstream redirect can't
 * make this a proxy for any other host. Null when a redirect leads off the
 * list or goes on too long.
 */
async function fetchAllowed(target: URL): Promise<Response | null> {
  let url = target
  for (let hop = 0; hop <= MAX_REDIRECTS; hop++) {
    const response = await fetch(url.toString(), {
      redirect: 'manual',
      cf: { cacheTtl: MAX_AGE, cacheEverything: true },
    } as RequestInit)
    const location = response.headers.get('location')
    if (response.status < 300 || response.status > 399 || !location)
      return response
    await response.body?.cancel()
    try {
      url = new URL(location, url)
    } catch {
      return null
    }
    if (!allowed(url)) return null
  }
  return null
}

export async function serveLogo(
  url: URL,
  request?: Request,
): Promise<Response> {
  let target: URL
  try {
    target = new URL(url.searchParams.get('u') ?? '')
  } catch {
    return new Response('Bad logo URL', { status: 400 })
  }
  if (!allowed(target)) {
    return new Response('Logo host not allowed', { status: 403 })
  }
  const upstream = await fetchAllowed(target)
  if (!upstream) return new Response('Logo unavailable', { status: 502 })
  const type = upstream.headers.get('content-type') ?? ''
  if (!upstream.ok || !type.startsWith('image/')) {
    return new Response('Logo unavailable', { status: 502 })
  }
  const headers = new Headers({
    'content-type': type,
    'cache-control': `public, max-age=${MAX_AGE}`,
    'access-control-allow-origin': '*',
    // SVG logos are served from our own origin: never let one run script or
    // load anything if it is opened directly.
    'content-security-policy':
      "default-src 'none'; style-src 'unsafe-inline'; sandbox",
  })
  const etag = upstream.headers.get('etag')
  const lastModified = upstream.headers.get('last-modified')
  if (etag) headers.set('etag', etag)
  if (lastModified) headers.set('last-modified', lastModified)
  if (etag && matches(request?.headers.get('if-none-match') ?? null, etag)) {
    await upstream.body?.cancel()
    return new Response(null, { status: 304, headers })
  }
  return new Response(upstream.body, { headers })
}
