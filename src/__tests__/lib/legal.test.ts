import { describe, expect, it } from 'vitest'
import { legalUrls, serveLegal } from '@/lib/legal/pages'

const at = (path: string) => new URL(`https://sportsline.dev${path}`)

describe('the privacy, terms and support pages', () => {
  it('aren’t published, or linked to, without an address to write to', () => {
    const url = at('/privacy')
    expect(serveLegal(new Request(url), url, '').status).toBe(404)
    expect(legalUrls('https://sportsline.dev', '')).toEqual({
      privacyUrl: null,
      termsUrl: null,
      supportUrl: null,
    })
    expect(legalUrls('https://sportsline.dev').privacyUrl).toBe(
      'https://sportsline.dev/privacy',
    )
  })

  it('name nobody’s own address', async () => {
    for (const path of ['/privacy', '/terms', '/support']) {
      const text = await serveLegal(new Request(at(path)), at(path)).text()
      const addresses = text.match(/[\w.+-]+@[\w-]+\.[a-z.]+/g) ?? []
      expect(new Set(addresses)).toEqual(new Set(['support@sportsline.dev']))
    }
  })
})
