/**
 * APNs with a stand-in for Apple: what's asked of it, that it could check
 * the signature, and what each of its answers means. Nothing here reaches
 * the network.
 */

import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'
import type { PushFailure } from '@/lib/push/webpush'
import type { CloudflareEnv } from '@/lib/db'
import type { ProviderToken } from '@/lib/push/apnsToken'
import {
  apnsConfig,
  apnsPayload,
  phoneEndpoint,
  phoneOf,
  sendApns,
} from '@/lib/push/apns'
import {
  RESIGN_AFTER_MS,
  currentProviderToken,
  providerTokens,
} from '@/lib/push/apnsToken'
import { alertSenders, sendAlert } from '@/lib/push/send'
import { b64urlDecode, sendPush } from '@/lib/push/webpush'

const TOKEN = 'ab'.repeat(32)
const MESSAGE = {
  title: 'FOLLOWING · CLE touchdown',
  body: 'PIT 24–31 CLE · Q4 1:42',
  url: '/?game=g1&play=p1&day=2026-12-25',
  tag: 'gm_1',
}
const MINUTE = 60_000

let p8 = ''
let publicKey: CryptoKey
const env = (more: Partial<CloudflareEnv> = {}) =>
  ({
    IOS_APP_IDS: 'V9VDN6JF7R.dev.sportsline.phone',
    APNS_KEY_ID: 'KEY1234567',
    APNS_PRIVATE_KEY: p8,
    ...more,
  }) as CloudflareEnv

beforeAll(async () => {
  const pair = (await crypto.subtle.generateKey(
    { name: 'ECDSA', namedCurve: 'P-256' },
    true,
    ['sign', 'verify'],
  )) as CryptoKeyPair
  publicKey = pair.publicKey
  const der = new Uint8Array(
    await crypto.subtle.exportKey('pkcs8', pair.privateKey),
  )
  const b64 = btoa(String.fromCharCode(...der)).replace(/(.{64})/g, '$1\n')
  p8 = `-----BEGIN PRIVATE KEY-----\n${b64}\n-----END PRIVATE KEY-----\n`
})
afterEach(() => vi.unstubAllGlobals())

/** Apple, answering each request with the next of `answers`. */
function apple(...answers: Array<[number, string?]>) {
  const asked: Array<{ url: string; headers: Headers; body: string }> = []
  vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
    asked.push({
      url,
      headers: new Headers(init.headers),
      body: init.body as string,
    })
    const [status, reason] = answers.shift() ?? [200]
    return Promise.resolve(
      new Response(reason ? JSON.stringify({ reason }) : null, { status }),
    )
  })
  return asked
}

/** A Durable Object's storage, and how often it was written. */
function store() {
  const kept = new Map<string, ProviderToken>()
  let signed = 0
  return {
    get: (key: string) => Promise.resolve(kept.get(key)),
    put: (key: string, value: ProviderToken) => {
      signed++
      kept.set(key, value)
      return Promise.resolve()
    },
    signed: () => signed,
  }
}

const sender = (e = env()) => ({
  config: apnsConfig(e)!,
  token: () => Promise.resolve('jwt'),
})
const phone = { environment: 'production' as const, token: TOKEN }

describe('apnsConfig', () => {
  it('is off without a key, a Key ID or an app', () => {
    expect(apnsConfig(env({ APNS_PRIVATE_KEY: undefined }))).toBeNull()
    expect(apnsConfig(env({ APNS_PRIVATE_KEY: ' ' }))).toBeNull()
    expect(apnsConfig(env({ APNS_KEY_ID: undefined }))).toBeNull()
    expect(apnsConfig(env({ IOS_APP_IDS: undefined }))).toBeNull()
    expect(alertSenders(env({ APNS_KEY_ID: '' }))).toBeNull()
  })

  it('takes the team and topic from the app, and a key per environment', () => {
    expect(apnsConfig(env())).toEqual({
      teamId: 'V9VDN6JF7R',
      topic: 'dev.sportsline.phone',
      keys: { production: { id: 'KEY1234567', privateKey: p8 } },
    })
    const both = env({
      APNS_SANDBOX_KEY_ID: 'KEY7654321',
      APNS_SANDBOX_PRIVATE_KEY: p8,
    })
    expect(apnsConfig(both)?.keys.sandbox?.id).toBe('KEY7654321')
  })
})

describe('the provider token', () => {
  it('is one Apple can check, naming the key and the team', async () => {
    const now = Date.now()
    const { token } = (await currentProviderToken(
      store(),
      apnsConfig(env())!,
      'production',
      now,
    ))!
    const [head, claims, signature] = token.split('.')
    const read = (part: string) =>
      JSON.parse(new TextDecoder().decode(b64urlDecode(part))) as unknown
    expect(read(head)).toEqual({ alg: 'ES256', kid: 'KEY1234567' })
    expect(read(claims)).toEqual({
      iss: 'V9VDN6JF7R',
      iat: Math.floor(now / 1000),
    })
    expect(
      await crypto.subtle.verify(
        { name: 'ECDSA', hash: 'SHA-256' },
        publicKey,
        b64urlDecode(signature),
        new TextEncoder().encode(`${head}.${claims}`),
      ),
    ).toBe(true)
  })

  it('is signed again only once it’s old, or the key changes', async () => {
    const kept = store()
    const at = (now: number, e = env()) =>
      currentProviderToken(kept, apnsConfig(e)!, 'production', now)
    const first = await at(0)
    expect(await at(RESIGN_AFTER_MS - 1)).toEqual(first)
    expect(kept.signed()).toBe(1)
    expect((await at(RESIGN_AFTER_MS))?.issuedAt).toBe(RESIGN_AFTER_MS)
    expect(kept.signed()).toBe(2)
    // Apple: no more than once every 20 minutes, no less than every 60.
    expect(RESIGN_AFTER_MS).toBeGreaterThan(20 * MINUTE)
    expect(RESIGN_AFTER_MS).toBeLessThan(60 * MINUTE)
    await at(RESIGN_AFTER_MS + 1, env({ APNS_KEY_ID: 'KEYNEW0000' }))
    expect(kept.signed()).toBe(3)
  })

  it('is asked of the Scheduler once by each isolate', async () => {
    const kept = store()
    const apnsToken = vi.fn((environment: 'production' | 'sandbox') =>
      currentProviderToken(kept, apnsConfig(env())!, environment),
    )
    const SCHEDULER = {
      idFromName: (name: string) => name,
      get: () => ({ apnsToken }),
    } as unknown as CloudflareEnv['SCHEDULER']
    const token = providerTokens({ SCHEDULER }, apnsConfig(env())!)
    expect(await token('production')).toBe(await token('production'))
    expect(apnsToken).toHaveBeenCalledTimes(1)
  })

  it('never quotes a key it can’t read', async () => {
    const bad = env({ APNS_PRIVATE_KEY: 'hunter2-not-a-key' })
    await expect(
      currentProviderToken(store(), apnsConfig(bad)!, 'production'),
    ).rejects.toThrow(/^The APNs key is not the text of a \.p8 file$/)
  })
})

describe('sendApns', () => {
  it('asks what Apple documents', async () => {
    const asked = apple([200])
    expect(await sendApns(phone, MESSAGE, sender())).toBe('sent')
    expect(asked[0].url).toBe(`https://api.push.apple.com/3/device/${TOKEN}`)
    const header = (name: string) => asked[0].headers.get(name)
    expect(header('authorization')).toBe('bearer jwt')
    expect(header('apns-topic')).toBe('dev.sportsline.phone')
    expect(header('apns-push-type')).toBe('alert')
    expect(header('apns-priority')).toBe('10')
    expect(header('apns-collapse-id')).toBe('gm_1')
    const expires = Number(header('apns-expiration')) - Date.now() / 1000
    expect(expires).toBeGreaterThan(590)
    expect(expires).toBeLessThanOrEqual(600)
    expect(JSON.parse(asked[0].body)).toEqual({
      aps: {
        alert: { title: MESSAGE.title, body: MESSAGE.body },
        sound: 'default',
        'thread-id': 'gm_1',
      },
      url: MESSAGE.url,
    })
  })

  it('sends a sandbox phone to the sandbox, if that has a key', async () => {
    const asked = apple()
    const sandbox = { ...phone, environment: 'sandbox' as const }
    const onFailed = vi.fn()
    expect(await sendApns(sandbox, MESSAGE, sender(), { onFailed })).toBe(
      'failed',
    )
    expect(asked).toEqual([])
    expect(onFailed).not.toHaveBeenCalled()
    const both = env({
      APNS_SANDBOX_KEY_ID: 'KEY7654321',
      APNS_SANDBOX_PRIVATE_KEY: p8,
    })
    expect(await sendApns(sandbox, MESSAGE, sender(both))).toBe('sent')
    expect(asked[0].url).toMatch(/^https:\/\/api\.sandbox\.push\.apple\.com\//)
  })

  it('forgets a dead phone, and only a dead one', async () => {
    const failures: Array<PushFailure> = []
    const send = () =>
      sendApns(phone, MESSAGE, sender(), {
        onFailed: (f) => failures.push(f),
      })
    apple(
      [410, 'Unregistered'],
      [410, 'ExpiredToken'],
      [400, 'BadDeviceToken'],
      [400, 'DeviceTokenNotForTopic'],
      [400, 'PayloadEmpty'],
      [403, 'InvalidProviderToken'],
      [429, 'TooManyRequests'],
      [503, 'ServiceUnavailable'],
    )
    const results = []
    for (let i = 0; i < 8; i++) results.push(await send())
    expect(results).toEqual([
      ...Array<string>(4).fill('gone'),
      ...Array<string>(4).fill('failed'),
    ])
    expect(failures.map((f) => `${f.status} ${f.reason}`)).toEqual([
      '400 PayloadEmpty',
      '403 InvalidProviderToken',
      '429 TooManyRequests',
      '503 ServiceUnavailable',
    ])
    expect(JSON.stringify(failures)).not.toContain(TOKEN)
  })

  it('keeps within Apple’s sizes', async () => {
    const long = {
      title: '🏈'.repeat(400),
      body: '🏈'.repeat(2000),
      url: `/?game=${'g'.repeat(500)}`,
      tag: `prediction-${'x'.repeat(100)}`,
    }
    expect(new TextEncoder().encode(apnsPayload(long)).length).toBeLessThan(
      4096,
    )
    expect(apnsPayload(long)).toContain('…')
    const asked = apple()
    await sendApns(phone, long, sender())
    expect(asked[0].headers.get('apns-collapse-id')).toMatch(/^[0-9a-f]{64}$/)
  })
})

describe('a phone among a Viewer’s devices', () => {
  it('has an endpoint only this server reads', () => {
    const endpoint = phoneEndpoint('sandbox', TOKEN.toUpperCase())
    expect(phoneOf(endpoint)).toEqual({ environment: 'sandbox', token: TOKEN })
    expect(phoneOf('https://web.push.apple.com/abc')).toBeNull()
    expect(phoneOf('apns:elsewhere:abcd')).toBeNull()
    expect(phoneOf('apns:production:../../x')).toBeNull()
  })

  it('is left alone, unsent, while there’s no key', async () => {
    const asked = apple()
    const device = {
      endpoint: phoneEndpoint('production', TOKEN),
      p256dh: '',
      auth: '',
    }
    expect(await sendAlert(device, MESSAGE, { web: null, phone: null })).toBe(
      'failed',
    )
    expect(asked).toEqual([])
  })

  it('is never sent to by a Worker from before iPhone Alerts', async () => {
    // What that Worker does with the row, after a rollback: nothing leaves.
    const asked = apple()
    const device = {
      endpoint: phoneEndpoint('production', TOKEN),
      p256dh: '',
      auth: '',
    }
    const keys = { publicKey: '', privateJwk: '', subject: '' }
    expect(await sendPush(device, '{}', keys)).toBe('gone')
    expect(asked).toEqual([])
  })
})
