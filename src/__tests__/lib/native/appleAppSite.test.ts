import { describe, expect, it } from 'vitest'
import { serveAppleAppSite } from '@/lib/native/appleAppSite'

describe('/.well-known/apple-app-site-association', () => {
  it('is a 404 until the app has an ID', () => {
    expect(serveAppleAppSite({}).status).toBe(404)
    expect(serveAppleAppSite({ IOS_APP_IDS: ' ' }).status).toBe(404)
  })

  it('names the apps as JSON', async () => {
    const res = serveAppleAppSite({
      IOS_APP_IDS:
        'ABCDE12345.dev.sportsline.phone, ABCDE12345.dev.sportsline.phone.dev',
    })
    expect(res.status).toBe(200)
    expect(res.headers.get('content-type')).toBe('application/json')
    expect(await res.json()).toEqual({
      webcredentials: {
        apps: [
          'ABCDE12345.dev.sportsline.phone',
          'ABCDE12345.dev.sportsline.phone.dev',
        ],
      },
    })
  })

  it('says nothing when any ID is malformed', () => {
    for (const id of [
      'dev.sportsline.phone',
      'XXXX.dev.sportsline.phone',
      'abcde12345.dev.sportsline.phone',
      'ABCDE12345.phone',
      'ABCDE12345.dev.*',
      'ABCDE12345.dev.sportsline.phone,nope',
    ])
      expect(serveAppleAppSite({ IOS_APP_IDS: id }).status, id).toBe(404)
  })
})
