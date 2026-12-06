/**
 * The logo copy: which hosts it copies, what it answers for bad input, and
 * revalidation (ETag / Last-Modified through, 304 on a match) for the Mac
 * app's image cache.
 */

import { afterEach, describe, expect, it, vi } from 'vitest'
import { proxiedLogo, serveLogo } from '@/lib/logoProxy'

const KC =
  'https://a.espncdn.com/combiner/i?img=/i/teamlogos/nfl/500-dark/kc.png&w=80&h=80'
const MLB_HEADSHOT =
  'https://img.mlbstatic.com/mlb-photos/image/upload/w_120/v1/people/592450/headshot/silo/current'

function logoUrl(target: string): URL {
  return new URL(`https://sportsline.test${proxiedLogo(target)}`)
}

function upstream(headers: Record<string, string>, status = 200) {
  const fetch = vi.fn(() =>
    Promise.resolve(new Response('PNG', { status, headers })),
  )
  vi.stubGlobal('fetch', fetch)
  return fetch
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('proxiedLogo', () => {
  it('copies the image hosts the app uses, and leaves others alone', () => {
    expect(proxiedLogo(KC)).toBe(`/logo?u=${encodeURIComponent(KC)}`)
    expect(proxiedLogo(MLB_HEADSHOT)).toBe(
      `/logo?u=${encodeURIComponent(MLB_HEADSHOT)}`,
    )
    expect(proxiedLogo('https://sleepercdn.com/avatars/abc')).toContain(
      '/logo?u=',
    )
    expect(proxiedLogo('https://example.com/x.png')).toBe(
      'https://example.com/x.png',
    )
    expect(proxiedLogo(null)).toBeNull()
  })
})

describe('serveLogo', () => {
  it('refuses other hosts and bad URLs without fetching', async () => {
    const fetch = upstream({ 'content-type': 'image/png' })
    expect(
      (
        await serveLogo(
          new URL('https://sportsline.test/logo?u=https://evil.example/x.png'),
        )
      ).status,
    ).toBe(403)
    expect(
      (await serveLogo(new URL('https://sportsline.test/logo?u=nope'))).status,
    ).toBe(400)
    expect(
      (
        await serveLogo(
          new URL(
            `https://sportsline.test/logo?u=${encodeURIComponent('http://a.espncdn.com/x.png')}`,
          ),
        )
      ).status,
    ).toBe(403)
    expect(fetch).not.toHaveBeenCalled()
  })

  it('copies an image with its validators', async () => {
    upstream({
      'content-type': 'image/png',
      etag: '"abc"',
      'last-modified': 'Wed, 01 Oct 2026 00:00:00 GMT',
    })
    const res = await serveLogo(logoUrl(MLB_HEADSHOT))
    expect(res.status).toBe(200)
    expect(await res.text()).toBe('PNG')
    expect(res.headers.get('etag')).toBe('"abc"')
    expect(res.headers.get('last-modified')).toBe(
      'Wed, 01 Oct 2026 00:00:00 GMT',
    )
    expect(res.headers.get('cache-control')).toBe('public, max-age=604800')
    expect(res.headers.get('content-security-policy')).toContain('sandbox')
  })

  it('answers 304 when the copy the client has is current', async () => {
    upstream({ 'content-type': 'image/png', etag: 'W/"abc"' })
    const same = await serveLogo(
      logoUrl(KC),
      new Request('https://sportsline.test/logo', {
        headers: { 'if-none-match': '"zzz", "abc"' },
      }),
    )
    expect(same.status).toBe(304)
    expect(same.headers.get('etag')).toBe('W/"abc"')
    expect(await same.text()).toBe('')

    upstream({ 'content-type': 'image/png', etag: '"new"' })
    const changed = await serveLogo(
      logoUrl(KC),
      new Request('https://sportsline.test/logo', {
        headers: { 'if-none-match': '"abc"' },
      }),
    )
    expect(changed.status).toBe(200)
    expect(await changed.text()).toBe('PNG')
  })

  it('follows a redirect only to an allowed host', async () => {
    const hops = (locations: Array<string>) => {
      const fetch = vi.fn((_url: string, _init?: RequestInit) => {
        const location = locations.shift()
        return Promise.resolve(
          location
            ? new Response(null, { status: 302, headers: { location } })
            : new Response('PNG', { headers: { 'content-type': 'image/png' } }),
        )
      })
      vi.stubGlobal('fetch', fetch)
      return fetch
    }

    // Off the list (or off https): refused, never fetched.
    for (const away of [
      'https://evil.example/x.png',
      'http://a.espncdn.com/i/kc.png',
    ]) {
      const fetch = hops([away])
      expect((await serveLogo(logoUrl(KC))).status, away).toBe(502)
      expect(fetch).toHaveBeenCalledTimes(1)
      expect(fetch.mock.calls[0]![1]).toMatchObject({ redirect: 'manual' })
    }

    // Within the list, relative or not: followed.
    const fetch = hops(['/i/teamlogos/nfl/500/kc.png'])
    const res = await serveLogo(logoUrl(KC))
    expect(res.status).toBe(200)
    expect(fetch.mock.calls.map(([url]) => url)).toEqual([
      KC,
      'https://a.espncdn.com/i/teamlogos/nfl/500/kc.png',
    ])

    // A loop gives up.
    const loop = hops(Array.from({ length: 10 }, () => KC))
    expect((await serveLogo(logoUrl(KC))).status).toBe(502)
    expect(loop).toHaveBeenCalledTimes(4)
  })

  it('says 502 when the upstream has no image', async () => {
    upstream({ 'content-type': 'text/html' }, 404)
    expect((await serveLogo(logoUrl(KC))).status).toBe(502)
    upstream({ 'content-type': 'text/html' })
    expect((await serveLogo(logoUrl(KC))).status).toBe(502)
  })
})
