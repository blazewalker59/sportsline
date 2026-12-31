/**
 * The sign-up list (docs/adr/0023), through Better Auth itself: Google's
 * answers are the only stand-in. Who gets an account, who doesn't, and that
 * nobody who has one is ever asked. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'
import { getAuth } from '@/lib/auth/server'
import {
  addToSignUpList,
  listedEmail,
  readSignUpList,
  removeFromSignUpList,
} from '@/lib/auth/signUpList'
import * as schema from '@/lib/db/schema'

type Opened = Awaited<ReturnType<typeof sqliteDb>>
const state = vi.hoisted(() => ({ db: null as unknown }))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('better-auth/tanstack-start', () => ({
  tanstackStartCookies: () => ({ id: 'none' }),
}))

const BASE = 'https://sportsline.dev'
const env = {
  DB: {},
  BETTER_AUTH_SECRET: 'test-secret-test-secret-test-secret',
  GOOGLE_CLIENT_ID: 'client',
  GOOGLE_CLIENT_SECRET: 'secret',
  ADMIN_EMAILS: 'owner@example.com',
} as unknown as CloudflareEnv

const b64 = (value: unknown) =>
  Buffer.from(JSON.stringify(value)).toString('base64url')

/** All the way through Google and back; where the browser ends up. */
async function signInWithGoogle(
  email: string,
  { sub = email, verified = true } = {},
): Promise<{ to: URL; signedIn: boolean }> {
  const auth = getAuth(env, BASE)
  const started = await auth.handler(
    new Request(`${BASE}/api/auth/sign-in/social`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', origin: BASE },
      body: JSON.stringify({
        provider: 'google',
        callbackURL: '/',
        errorCallbackURL: '/',
      }),
    }),
  )
  const { url } = (await started.json()) as { url: string }
  const cookie = started.headers
    .getSetCookie()
    .map((c) => c.split(';')[0])
    .join('; ')
  const now = Math.floor(Date.now() / 1000)
  const idToken = `${b64({ alg: 'RS256' })}.${b64({
    iss: 'https://accounts.google.com',
    aud: 'client',
    sub,
    email,
    email_verified: verified,
    name: 'Someone',
    iat: now,
    exp: now + 3600,
  })}.x`
  vi.stubGlobal(
    'fetch',
    vi.fn(() =>
      Promise.resolve(
        Response.json({
          access_token: 'at',
          id_token: idToken,
          expires_in: 3600,
          token_type: 'Bearer',
        }),
      ),
    ),
  )
  const back = new URL(`${BASE}/api/auth/callback/google`)
  back.searchParams.set('code', 'code')
  back.searchParams.set('state', new URL(url).searchParams.get('state')!)
  const res = await auth.handler(new Request(back, { headers: { cookie } }))
  vi.unstubAllGlobals()
  return {
    to: new URL(res.headers.get('location')!, BASE),
    signedIn: res.headers
      .getSetCookie()
      .some((c) => /session_token=[^;]+/.test(c)),
  }
}

describe('listedEmail', () => {
  it.each([
    [' Sam.Rivera@Example.com ', 'sam.rivera@example.com'],
    ['S.a.m+sports@Gmail.com', 'sam@gmail.com'],
    ['sam@googlemail.com', 'sam@gmail.com'],
    ['a+b@example.com', 'a+b@example.com'],
    ['x9y8@privaterelay.appleid.com', 'x9y8@privaterelay.appleid.com'],
  ])('reads %s as %s', (typed, key) => expect(listedEmail(typed)).toBe(key))

  it.each([
    '',
    'sam',
    'sam@',
    '@example.com',
    'a@b@example.com',
    '+x@gmail.com',
  ])('takes no %j', (typed) => expect(listedEmail(typed)).toBeNull())

  it('takes no letter that only lower-cases into another', () => {
    expect(listedEmail('\u212aim@example.com')).toBeNull()
  })
})

describe.skipIf(!isBun)('who may make an account', () => {
  let opened: Opened
  const db = () => opened.db as unknown as Db.Database

  beforeEach(async () => {
    opened = await sqliteDb()
    opened.sqlite.run('PRAGMA foreign_keys = ON')
    state.db = opened.db
    vi.spyOn(console, 'error').mockImplementation(() => undefined)
  })
  afterEach(() => {
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  const counts = async () => ({
    users: (await opened.db.select().from(schema.user)).length,
    accounts: (await opened.db.select().from(schema.account)).length,
    sessions: (await opened.db.select().from(schema.session)).length,
  })

  it('turns away someone who isn’t listed, and keeps nothing of them', async () => {
    const { to, signedIn } = await signInWithGoogle('stranger@example.com')
    expect(to.pathname).toBe('/')
    expect(to.searchParams.get('error')).toBe('not_invited')
    expect(signedIn).toBe(false)
    expect(await counts()).toEqual({ users: 0, accounts: 0, sessions: 0 })
  })

  it('takes someone listed, however it was typed', async () => {
    await addToSignUpList(db(), { email: ' Sam.Rivera@GMAIL.com ' })
    const { to, signedIn } = await signInWithGoogle('samrivera@gmail.com')
    expect(to.searchParams.has('error')).toBe(false)
    expect(signedIn).toBe(true)
    expect(await counts()).toEqual({ users: 1, accounts: 1, sessions: 1 })
    // Nothing of Google's is kept but who they are, this time or the next.
    await signInWithGoogle('samrivera@gmail.com')
    expect(await opened.db.select().from(schema.account)).toMatchObject([
      { accessToken: null, refreshToken: null, idToken: null },
    ])
    expect(await readSignUpList(db())).toEqual([
      { email: 'Sam.Rivera@GMAIL.com', joined: true },
    ])
  })

  it('doesn’t take a listed address nobody has proven is theirs', async () => {
    await addToSignUpList(db(), { email: 'sam@example.com' })
    const { to } = await signInWithGoogle('sam@example.com', {
      verified: false,
    })
    expect(to.searchParams.get('error')).toBe('not_invited')
    expect((await counts()).users).toBe(0)
  })

  it('always takes the owner', async () => {
    expect((await signInWithGoogle('Owner@example.com')).signedIn).toBe(true)
  })

  it('never asks about an account that exists', async () => {
    await addToSignUpList(db(), { email: 'sam@example.com' })
    await signInWithGoogle('sam@example.com', { sub: 'g1' })
    expect(
      await removeFromSignUpList(db(), { email: 'SAM@example.com' }),
    ).toEqual([])
    // The same Google account, with its old address and with a new one.
    for (const email of ['sam@example.com', 'sam.new@example.com'])
      expect((await signInWithGoogle(email, { sub: 'g1' })).signedIn).toBe(true)
    expect((await counts()).users).toBe(1)
  })

  it('adds once, and says what isn’t an address', async () => {
    await addToSignUpList(db(), { email: 'sam@gmail.com' })
    expect(
      await addToSignUpList(db(), { email: 's.am@gmail.com' }),
    ).toHaveLength(1)
    await expect(addToSignUpList(db(), { email: 'sam' })).rejects.toThrow(
      'doesn’t look like an email',
    )
  })
})
