/**
 * The iPhone app's Sign in with Apple, end to end through Better Auth on
 * the real migrations. Apple is a stand-in with a key pair of its own: its
 * tokens are really signed and really checked. Bun only.
 */

import { SignJWT, exportJWK, exportPKCS8, generateKeyPair } from 'jose'
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv, Database } from '@/lib/db'
import { verifyToken } from '@/lib/agents/tokens'
import { addToSignUpList } from '@/lib/auth/signUpList'
import { signInWithApple } from '@/lib/native/appleSignIn'
import { deleteAccount } from '@/lib/viewer/deleteAccount'

const state = vi.hoisted(() => ({ db: null as unknown }))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('better-auth/tanstack-start', () => ({
  tanstackStartCookies: () => ({ id: 'none' }),
}))

const APP = 'dev.sportsline.phone'
const NONCE = 'n'.repeat(43)
const RELAY = 'x9y8z7@privaterelay.appleid.com'

const hex = async (text: string) =>
  Buffer.from(
    await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text)),
  ).toString('hex')

describe.skipIf(!isBun)('Sign in with Apple', () => {
  let apple: CryptoKeyPair
  let stranger: CryptoKeyPair
  let env: CloudflareEnv
  let sqlite: Awaited<ReturnType<typeof sqliteDb>>['sqlite']
  let asked: Array<{ path: string; form: URLSearchParams }>
  const db = () => state.db as Database

  beforeAll(async () => {
    apple = await generateKeyPair('RS256', { extractable: true })
    stranger = await generateKeyPair('RS256', { extractable: true })
  })

  beforeEach(async () => {
    const opened = await sqliteDb()
    state.db = opened.db
    sqlite = opened.sqlite
    sqlite.run('PRAGMA foreign_keys = ON')
    asked = []
    const stub = {
      idFromName: (id: string) => id,
      get: () => ({
        forget: () => Promise.resolve(),
        hangUp: () => Promise.resolve(),
      }),
    }
    env = {
      DB: {},
      BETTER_AUTH_SECRET: 'test-secret-test-secret-test-secret',
      KALSHI_ENCRYPTION_KEY: Buffer.alloc(32, 7).toString('base64'),
      IOS_APP_IDS: `V9VDN6JF7R.${APP}`,
      APPLE_SIGN_IN: 'on',
      VIEWER_SYNC: stub,
      LIVE_HUB: stub,
    } as unknown as CloudflareEnv
    const jwk = {
      ...(await exportJWK(apple.publicKey)),
      kid: 'k1',
      alg: 'RS256',
      use: 'sig',
    }
    vi.stubGlobal('fetch', (input: string | URL | Request, init?: RequestInit) => {
      const url = new URL(input instanceof Request ? input.url : input)
      if (url.origin !== 'https://appleid.apple.com')
        throw new Error('unexpected network fetch')
      if (url.pathname === '/auth/keys')
        return Promise.resolve(Response.json({ keys: [jwk] }))
      asked.push({
        path: url.pathname,
        form: new URLSearchParams(String(init?.body)),
      })
      return Promise.resolve(
        url.pathname === '/auth/token'
          ? Response.json({ refresh_token: 'apple-refresh' })
          : new Response(''),
      )
    })
    vi.spyOn(console, 'error').mockImplementation(() => undefined)
    vi.spyOn(console, 'warn').mockImplementation(() => undefined)
  })
  afterEach(() => {
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  let made = 0
  async function identity(
    over: Record<string, unknown> = {},
    key = apple.privateKey,
  ) {
    const now = Math.floor(Date.now() / 1000)
    return new SignJWT({
      iss: 'https://appleid.apple.com',
      aud: APP,
      sub: 'apple-1',
      email: RELAY,
      email_verified: 'true',
      iat: now,
      exp: now + 86_400,
      nonce: await hex(NONCE),
      jti: String(++made),
      ...over,
    })
      .setProtectedHeader({ alg: 'RS256', kid: 'k1' })
      .sign(key)
  }
  async function signIn(identityToken: string, more: object = {}) {
    const res = await signInWithApple(
      new Request('https://sportsline.dev/native/connect/apple', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({
          identityToken,
          authorizationCode: 'code-1',
          nonce: NONCE,
          name: 'iPhone',
          ...more,
        }),
      }),
      env,
    )
    return {
      status: res.status,
      json: (await res.json()) as {
        token?: string
        error?: { code: string; email?: string }
      },
    }
  }
  const count = (table: string) =>
    (sqlite.query(`SELECT count(*) n FROM ${table}`).get() as { n: number }).n

  it('says who to add when they aren’t on the list, and keeps nothing', async () => {
    const { status, json } = await signIn(await identity())
    expect(status).toBe(403)
    expect(json.error).toMatchObject({ code: 'not_invited', email: RELAY })
    expect([count('user'), count('account'), count('verification')]).toEqual([
      0, 0, 0,
    ])
  })

  it('signs in a friend who hides their email, and again without it', async () => {
    await addToSignUpList(db(), { email: RELAY })
    const { status, json } = await signIn(await identity(), {
      firstName: 'Sam',
      lastName: 'Rivera',
    })
    expect(status).toBe(200)
    const caller = await verifyToken(db(), json.token!)
    expect(caller).toMatchObject({ kind: 'device', scopes: ['read', 'account'] })
    expect(sqlite.query('SELECT name, email FROM user').all()).toEqual([
      { name: 'Sam Rivera', email: RELAY },
    ])
    // Off the list by then, and Apple leaving the email out.
    sqlite.run('DELETE FROM sign_up_list')
    const again = await signIn(await identity({ email: undefined }))
    expect(again.status).toBe(200)
    expect(await verifyToken(db(), again.json.token!)).toMatchObject({
      viewerId: caller!.viewerId,
    })
    expect(count('user')).toBe(1)
    // A phone's sign-in is its token: no browser session is left open.
    expect(count('session')).toBe(0)
  })

  it('takes each of Apple’s tokens once', async () => {
    await addToSignUpList(db(), { email: RELAY })
    const token = await identity()
    expect((await signIn(token)).status).toBe(200)
    expect((await signIn(token)).status).toBe(400)
    expect(count('api_tokens')).toBe(1)
  })

  it('refuses anything not made by Apple, for this app, just now', async () => {
    await addToSignUpList(db(), { email: RELAY })
    const ago = Math.floor(Date.now() / 1000) - 700
    const bad: Array<[string, string, object?]> = [
      ['another signer', await identity({}, stranger.privateKey)],
      ['another app', await identity({ aud: 'com.example.other' })],
      ['another issuer', await identity({ iss: 'https://example.com' })],
      ['old', await identity({ iat: ago })],
      ['no nonce', await identity({ nonce: undefined })],
      ['another nonce', await identity(), { nonce: 'm'.repeat(43) }],
      ['nonce left out', await identity(), { nonce: undefined }],
      ['not a token', 'nonsense'],
    ]
    for (const [what, token, more] of bad)
      expect((await signIn(token, more)).json.error?.code, what).toBe(
        'invalid_sign_in',
      )
    expect([count('user'), count('api_tokens')]).toEqual([0, 0])
  })

  it('joins an account only by an address Apple says is verified', async () => {
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','Sam','sam@example.com',1,0,0)",
    )
    const no = await signIn(
      await identity({ email: 'sam@example.com', email_verified: 'false' }),
    )
    expect(no.status).toBe(400)
    expect(count('account')).toBe(0)
    const yes = await signIn(await identity({ email: 'sam@example.com' }))
    expect(await verifyToken(db(), yes.json.token!)).toMatchObject({
      viewerId: 'u1',
    })
  })

  it('tells Apple when the account is deleted, once there’s a key', async () => {
    const key = await generateKeyPair('ES256', { extractable: true })
    env.APPLE_SIGN_IN_KEY_ID = 'KEY1234567'
    env.APPLE_SIGN_IN_PRIVATE_KEY = await exportPKCS8(key.privateKey)
    await addToSignUpList(db(), { email: RELAY })
    await signIn(await identity())
    expect(asked[0].path).toBe('/auth/token')
    expect(asked[0].form.get('code')).toBe('code-1')
    // Kept sealed.
    expect(
      JSON.stringify(sqlite.query('SELECT * FROM account').all()),
    ).not.toContain('apple-refresh')
    const { id } = sqlite.query('SELECT id FROM user').get() as { id: string }
    await deleteAccount({
      db: db(),
      env,
      viewer: { id, email: RELAY, name: 'Sam', image: null },
    })
    expect(count('user')).toBe(0)
    expect(asked[1].path).toBe('/auth/revoke')
    expect(asked[1].form.get('token')).toBe('apple-refresh')
    expect(asked[1].form.get('client_id')).toBe(APP)
  })

  it('asks Apple nothing without a key, and can be switched off', async () => {
    await addToSignUpList(db(), { email: RELAY })
    expect((await signIn(await identity())).status).toBe(200)
    expect(asked).toEqual([])
    env.APPLE_SIGN_IN = 'off'
    expect((await signIn(await identity())).status).toBe(404)
  })
})
