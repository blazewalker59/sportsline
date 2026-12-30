/**
 * The native app's "Sign in with browser" (/native/connect), in process:
 * the real migrations on Bun's in-memory SQLite and Requests. Better Auth
 * is a stand-in: signInSocial hands back a Google URL and its state
 * cookie; a session is the cookie `session=<id>` of a row in `sessions`.
 * Bun only.
 */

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
import type { CloudflareEnv } from '@/lib/db'
import type * as Db from '@/lib/db'
import type * as Connect from '@/lib/native/connect'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import type { Allowance, RateWindow } from '@/lib/agents/rateLimit'
import { hitAllowance } from '@/lib/agents/rateLimit'

type AppDb = Awaited<ReturnType<typeof sqliteDb>>['db']

const auth = vi.hoisted(() => ({
  db: null as unknown,
  /** Signed-in sessions by cookie value. */
  sessions: new Map<string, { userId: string; createdAt: Date }>(),
  signInCalls: [] as Array<unknown>,
  /** What went to reportError (less the env). */
  reported: [] as Array<unknown>,
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => auth.db,
  getDb: () => auth.db,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: (...args: Array<unknown>) => {
    auth.reported.push(args.slice(1))
    return Promise.resolve()
  },
  isAdmin: () => false,
}))
vi.mock('@/lib/auth/server', () => ({
  getAuth: () => ({
    api: {
      signInSocial: (options: unknown) => {
        auth.signInCalls.push(options)
        const headers = new Headers()
        headers.append(
          'set-cookie',
          'better-auth.state=abc; Path=/; HttpOnly; SameSite=Lax',
        )
        return Promise.resolve({
          headers,
          response: {
            url: 'https://accounts.google.com/o/oauth2/v2/auth?client_id=x&state=abc&prompt=consent',
            redirect: true,
          },
        })
      },
      getSession: ({ headers }: { headers: Headers }) => {
        const id = /(?:^|;\s*)session=([^;]+)/.exec(
          headers.get('cookie') ?? '',
        )?.[1]
        const session = id ? auth.sessions.get(id) : undefined
        return Promise.resolve(
          session
            ? {
                user: {
                  id: session.userId,
                  name: 'Viewer',
                  email: 'v@example.com',
                },
                session: { id, createdAt: session.createdAt },
              }
            : null,
        )
      },
    },
  }),
}))

const BASE = 'https://sportsline.dev'
const REDIRECT = 'http://127.0.0.1:53682/callback'
const STATE = 'Zm9vYmFyYmF6cXV4MTIz'
const rates = new Map<string, Map<string, RateWindow>>()
const env = {
  DB: {},
  BETTER_AUTH_SECRET: 'test-secret-test-secret-test-secret',
  VIEWER_SYNC: {
    idFromName: (viewerId: string) => viewerId,
    get: (viewerId: string) => ({
      start: () => Promise.resolve(),
      hitRate: (tokenId: string, allowance: Allowance) => {
        if (!rates.has(viewerId)) rates.set(viewerId, new Map())
        return Promise.resolve(hitAllowance(rates.get(viewerId)!, tokenId, allowance, Date.now()))
      },
    }),
  },
} as unknown as CloudflareEnv

const connectUrl = (params: Record<string, string>) =>
  `${BASE}/native/connect?${new URLSearchParams(params)}`

/** The pending cookie's `name=value` from a start response. */
function pendingCookie(res: Response): string {
  const cookie = res.headers
    .getSetCookie()
    .find((c) => c.startsWith('sl_native_connect='))
  expect(cookie).toBeDefined()
  return cookie!.split(';')[0]!
}

describe.skipIf(!isBun)('/native/connect', () => {
  let connect: typeof Connect
  let serveApiV1: typeof ServeApiV1
  const serve = (request: Request) =>
    connect.serveNativeConnect(request, env)

  /** Start a sign-in, then sign in (a fresh session), then complete it. */
  async function signIn(
    params: Record<string, string> = { redirect: REDIRECT, state: STATE },
    sessionAt = () => new Date(),
  ) {
    const started = await serve(new Request(connectUrl(params)))
    const pending = pendingCookie(started)
    const id = crypto.randomUUID()
    auth.sessions.set(id, { userId: 'u1', createdAt: sessionAt() })
    return {
      started,
      pending,
      complete: (extra = '') =>
        serve(
          new Request(`${BASE}/native/connect/complete${extra}`, {
            headers: { cookie: `${pending}; session=${id}` },
          }),
        ),
    }
  }

  let sqlite: Awaited<ReturnType<typeof sqliteDb>>['sqlite']

  beforeAll(async () => {
    const made = await sqliteDb()
    sqlite = made.sqlite
    auth.db = made.db
    sqlite.run('PRAGMA foreign_keys = ON') // as D1 has them
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','Viewer','v@example.com',1,0,0)",
    )
    connect = await import('@/lib/native/connect')
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
  })

  beforeEach(() => {
    auth.signInCalls.length = 0
    auth.reported.length = 0
    vi.useRealTimers()
  })

  describe('start', () => {
    it('goes straight to Google’s account chooser, back to /complete', async () => {
      const res = await serve(
        new Request(connectUrl({ redirect: REDIRECT, state: STATE })),
      )
      expect(res.status).toBe(302)
      const to = new URL(res.headers.get('location')!)
      expect(to.host).toBe('accounts.google.com')
      expect(to.searchParams.get('prompt')).toBe('select_account')
      expect(auth.signInCalls[0]).toMatchObject({
        body: {
          provider: 'google',
          callbackURL: '/native/connect/complete',
          errorCallbackURL: '/native/connect/complete',
        },
      })
      const cookies = res.headers.getSetCookie()
      expect(cookies.some((c) => c.startsWith('better-auth.state='))).toBe(true)
      const pending = cookies.find((c) => c.startsWith('sl_native_connect='))
      expect(pending).toMatch(/Path=\/native\/connect/)
      expect(pending).toMatch(/Max-Age=300/)
      expect(pending).toMatch(/HttpOnly/)
      expect(pending).toMatch(/Secure/)
    })

    it('refuses any redirect but the app’s loopback /callback, going nowhere', async () => {
      for (const redirect of [
        '',
        'https://127.0.0.1:53682/callback',
        'http://127.0.0.1/callback',
        'http://127.0.0.1:0/callback',
        'http://127.0.0.1:70000/callback',
        'http://127.0.0.1:53682/callback/',
        'http://127.0.0.1:53682/callback?x=1',
        'http://127.0.0.1:53682/callback#x',
        'http://127.0.0.1:53682/other',
        'http://evil.example:53682/callback',
        'http://127.0.0.1.evil.example:53682/callback',
        'http://user@127.0.0.1:53682/callback',
        'http://[::1]:53682/callback',
        'http://LOCALHOST:53682/callback',
        'sportsline://callback',
        'javascript:alert(1)//127.0.0.1:1/callback',
      ]) {
        const res = await serve(
          new Request(connectUrl({ redirect, state: STATE })),
        )
        expect(res.status, redirect).toBe(400)
        expect(res.headers.get('location'), redirect).toBeNull()
        expect(res.headers.get('content-type')).toMatch(/^text\/html/)
      }
      expect(auth.signInCalls).toHaveLength(0)
      expect(connect.validRedirect('http://localhost:8080/callback')).toBe(
        'http://localhost:8080/callback',
      )
    })

    it('needs the app’s state', async () => {
      for (const state of ['', 'short', 'has space in it', 'a'.repeat(257)]) {
        const res = await serve(
          new Request(connectUrl({ redirect: REDIRECT, state })),
        )
        expect(res.status, state).toBe(400)
      }
    })

    it('is only a GET', async () => {
      const res = await serve(
        new Request(connectUrl({ redirect: REDIRECT, state: STATE }), {
          method: 'POST',
        }),
      )
      expect(res.status).toBe(405)
    })
  })

  describe('complete', () => {
    it('hands the app a device token for the signed-in Viewer', async () => {
      const { complete } = await signIn({
        redirect: REDIRECT,
        state: STATE,
        name: 'Studio\u0000 Mac',
      })
      const res = await complete()
      expect(res.status).toBe(302)
      const back = new URL(res.headers.get('location')!)
      expect(`${back.origin}${back.pathname}`).toBe(REDIRECT)
      expect(back.searchParams.get('state')).toBe(STATE)
      const token = back.searchParams.get('token')!
      expect(token).toMatch(/^sl_/)
      expect(res.headers.get('set-cookie')).toMatch(
        /^sl_native_connect=;.*Max-Age=0/,
      )

      const me = await serveApiV1(
        new Request(`${BASE}/api/v1/me`, {
          headers: { authorization: `Bearer ${token}` },
        }),
        env,
      )
      expect(me.status).toBe(200)
      const { apiTokens } = await import('@/lib/db/schema')
      const { eq } = await import('drizzle-orm')
      const row = await (auth.db as AppDb)
        .select()
        .from(apiTokens)
        .where(eq(apiTokens.prefix, token.slice(0, 10)))
        .get()
      expect(row).toMatchObject({
        viewerId: 'u1',
        kind: 'device',
        name: 'Studio Mac',
        scopes: ['read', 'account'],
      })
    })

    it('completes each sign-in once', async () => {
      const { complete } = await signIn()
      expect((await complete()).status).toBe(302)
      const again = await complete()
      expect(again.status).toBe(400)
      expect(again.headers.get('location')).toBeNull()
    })

    it('needs a session made by this sign-in, not an older one', async () => {
      const { complete } = await signIn(undefined, () => new Date(Date.now() - 60_000))
      const res = await complete()
      const back = new URL(res.headers.get('location')!)
      expect(back.searchParams.get('error')).toBe('access_denied')
      expect(back.searchParams.get('state')).toBe(STATE)
      expect(back.searchParams.has('token')).toBe(false)
    })

    it('tells the app when they aren’t on the sign-up list', async () => {
      const { complete } = await signIn()
      const back = new URL(
        (await complete('?error=not_invited')).headers.get('location')!,
      )
      expect(back.searchParams.get('error')).toBe('not_invited')
      expect(back.searchParams.get('state')).toBe(STATE)
      expect(back.searchParams.has('token')).toBe(false)
    })

    it('passes a cancelled Google sign-in back to the app', async () => {
      const { complete } = await signIn()
      const back = new URL(
        (await complete('?error=access_denied')).headers.get('location')!,
      )
      expect(back.searchParams.get('error')).toBe('access_denied')
      expect(back.searchParams.has('token')).toBe(false)
    })

    it('expires after five minutes', async () => {
      vi.useFakeTimers({ now: new Date('2026-12-05T12:00:00Z'), toFake: ['Date'] })
      const { complete } = await signIn()
      vi.setSystemTime(new Date('2026-12-05T12:05:01Z'))
      const res = await complete()
      expect(res.status).toBe(400)
      expect(res.headers.get('location')).toBeNull()
    })

    it('refuses a missing or forged request', async () => {
      const id = crypto.randomUUID()
      auth.sessions.set(id, { userId: 'u1', createdAt: new Date() })
      const forged = btoa(
        JSON.stringify({
          id: crypto.randomUUID(),
          redirect: 'http://127.0.0.1:1/callback',
          state: STATE,
          name: 'Mac',
          at: Date.now(),
        }),
      )
      const { pending } = await signIn()
      const [, value] = pending.split('=')
      const [body] = value!.split('.')
      for (const cookie of [
        `session=${id}`,
        `sl_native_connect=${forged}.AAAA; session=${id}`,
        `sl_native_connect=${forged}.${value!.split('.')[1]}; session=${id}`,
        `sl_native_connect=${body}.; session=${id}`,
      ]) {
        const res = await serve(
          new Request(`${BASE}/native/connect/complete`, {
            headers: { cookie },
          }),
        )
        expect(res.status, cookie).toBe(400)
        expect(res.headers.get('location')).toBeNull()
      }
    })

    it('keeps at most ten Mac apps signed in, dropping the oldest', async () => {
      const { apiTokens } = await import('@/lib/db/schema')
      const { and, eq, isNull } = await import('drizzle-orm')
      for (let i = 0; i < connect.MAX_DEVICES + 2; i++)
        expect((await (await signIn()).complete()).status).toBe(302)
      const active = await (auth.db as AppDb)
        .select()
        .from(apiTokens)
        .where(
          and(
            eq(apiTokens.viewerId, 'u1'),
            eq(apiTokens.kind, 'device'),
            isNull(apiTokens.revokedAt),
          ),
        )
      expect(active).toHaveLength(connect.MAX_DEVICES)
    })

    it('at the cap, signs out the least recently used app, never the new one', async () => {
      const { apiTokens, pushSubscriptions } =
        await import('@/lib/db/schema')
      const { and, eq, isNull } = await import('drizzle-orm')
      const db = auth.db as AppDb
      const live = () =>
        db
          .select()
          .from(apiTokens)
          .where(
            and(
              eq(apiTokens.viewerId, 'u1'),
              eq(apiTokens.kind, 'device'),
              isNull(apiTokens.revokedAt),
            ),
          )
      // Fill to the cap, every existing app used recently; one the longest ago.
      while ((await live()).length < connect.MAX_DEVICES)
        expect((await (await signIn()).complete()).status).toBe(302)
      const existing = await live()
      const stalest = existing[3]!.id
      for (const [i, row] of existing.entries()) {
        await db
          .update(apiTokens)
          .set({
            lastUsedAt: new Date(
              Date.now() - (row.id === stalest ? 86_400_000 : 60_000 + i),
            ).toISOString(),
          })
          .where(eq(apiTokens.id, row.id))
        // Each an iPhone with Alerts on.
        await db.insert(pushSubscriptions).values({
          endpoint: `apns:production:${i}`,
          viewerId: 'u1',
          p256dh: '',
          auth: '',
          createdAt: '',
          tokenId: row.id,
        })
      }

      const res = await (await signIn()).complete()
      expect(res.status).toBe(302)
      const token = new URL(res.headers.get('location')!).searchParams.get(
        'token',
      )
      const after = await live()
      expect(after).toHaveLength(connect.MAX_DEVICES)
      expect(after.map((r) => r.id)).not.toContain(stalest)
      // Its Alerts go with it, and only its.
      const phones = await db.select().from(pushSubscriptions)
      expect(phones).toHaveLength(existing.length - 1)
      expect(phones.map((p) => p.tokenId)).not.toContain(stalest)
      // The new one (last_used_at NULL) is still signed in.
      const fresh = after.find((r) => r.lastUsedAt === null)
      expect(fresh).toBeDefined()
      expect(token?.startsWith(fresh!.prefix)).toBe(true)
    })
  })

  it('gives the Mac exactly its token or error, and the state', async () => {
    const signedIn = await (await signIn()).complete()
    const location = signedIn.headers.get('location')!
    const token = new URL(location).searchParams.get('token')
    expect(token).toMatch(/^sl_/)
    expect(location).toBe(`${REDIRECT}?token=${token}&state=${STATE}`)
    const cancelled = await (await signIn()).complete('?error=access_denied')
    expect(cancelled.headers.get('location')).toBe(
      `${REDIRECT}?error=access_denied&state=${STATE}`,
    )
  })

  // The iPhone app's flow (docs/adr/0013, "Phone sign-in").
  describe('from an iPhone', () => {
    const LINK = 'https://sportsline.dev/native/connect/done'
    const SCHEME = 'sportsline://native/callback'
    const VERIFIER = 'dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk'
    // RFC 7636, appendix B: the challenge for that verifier.
    const CHALLENGE = 'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM'
    const NOW = new Date('2026-12-05T12:00:00Z')

    const phone = (more: Record<string, string> = {}) => ({
      redirect: LINK,
      state: STATE,
      code_challenge: CHALLENGE,
      code_challenge_method: 'S256',
      name: 'iPhone',
      ...more,
    })
    const post = (body: unknown, init: RequestInit = {}, e = env) =>
      connect.serveNativeConnect(
        new Request(`${BASE}/native/connect/token`, {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: typeof body === 'string' ? body : JSON.stringify(body),
          ...init,
        }),
        e,
      )
    const redeem = (code: string, more: Record<string, unknown> = {}) =>
      post({ code, code_verifier: VERIFIER, state: STATE, ...more })
    const codeOf = (res: Response) =>
      new URL(res.headers.get('location')!).searchParams.get('code')!
    const newCode = async (more?: Record<string, string>) =>
      codeOf(await (await signIn(phone(more))).complete())
    const count = (sql: string) =>
      (sqlite.query(sql).get() as { n: number }).n
    const tokens = () => count('SELECT count(*) n FROM api_tokens')
    const codes = () =>
      count(
        "SELECT count(*) n FROM verification WHERE identifier LIKE 'native-%'",
      )

    beforeEach(() => {
      vi.useFakeTimers({ now: NOW, toFake: ['Date'] })
      sqlite.run('DELETE FROM verification')
      sqlite.run('DELETE FROM api_tokens')
    })
    afterEach(() => {
      vi.useRealTimers()
      vi.restoreAllMocks()
    })

    it.each([LINK, SCHEME])('signs in through %s', async (redirect) => {
      const logs = (['log', 'info', 'warn', 'error'] as const).map((level) =>
        vi.spyOn(console, level).mockImplementation(() => {}),
      )
      const { started, complete } = await signIn(phone({ redirect }))
      expect(new URL(started.headers.get('location')!).host).toBe(
        'accounts.google.com',
      )
      const done = await complete()
      expect(done.status).toBe(302)
      const back = done.headers.get('location')!
      const code = codeOf(done)
      expect(code).toMatch(/^[\w-]{43}$/)
      expect(back).toBe(`${redirect}?code=${code}&state=${STATE}&end=1`)
      expect(done.headers.get('set-cookie')).toMatch(/Max-Age=0/)
      // Nothing is minted until the app redeems it.
      expect(tokens()).toBe(0)

      const res = await redeem(code)
      expect(res.status).toBe(200)
      expect(res.headers.get('cache-control')).toBe('no-store')
      expect(res.headers.get('set-cookie')).toBeNull()
      expect(res.headers.get('access-control-allow-origin')).toBeNull()
      const body = (await res.json()) as { token: string }
      expect(Object.keys(body)).toEqual(['token'])
      expect(body.token).toMatch(/^sl_/)

      const viewer = await serveApiV1(
        new Request(`${BASE}/api/v1/viewer`, {
          headers: { authorization: `Bearer ${body.token}` },
        }),
        env,
      )
      expect(await viewer.json()).toMatchObject({
        viewer: { id: 'u1' },
        device: { name: 'iPhone', scopes: ['read', 'account'] },
      })
      expect(
        sqlite.query('SELECT kind, viewer_id FROM api_tokens').all(),
      ).toEqual([{ kind: 'device', viewer_id: 'u1' }])

      // The token and verifier are nowhere but that answer and the app; the
      // code is only in the redirect.
      const kept = JSON.stringify([
        sqlite.query('SELECT * FROM verification').all(),
        sqlite.query('SELECT * FROM api_tokens').all(),
        logs.map((spy) => spy.mock.calls),
        auth.reported,
        started.headers.get('location'),
        started.headers.getSetCookie(),
      ])
      for (const secret of [body.token, VERIFIER, code])
        expect(kept).not.toContain(secret)
      expect(back).not.toContain(body.token)
      expect(back).not.toContain(VERIFIER)
    })

    // WebKit keeps the `#` Google's redirect ends in, and the first TestFlight
    // build splits the query without dropping it.
    it.each([LINK, SCHEME])(
      'can be read with a fragment on the end, through %s',
      async (redirect) => {
        const { complete } = await signIn(phone({ redirect }))
        const done = (await complete()).headers.get('location')!
        const { complete: cancel } = await signIn(phone({ redirect }))
        const cancelled = (await cancel('?error=access_denied')).headers.get(
          'location',
        )!
        expect(cancelled).toBe(
          `${redirect}?error=access_denied&state=${STATE}&end=1`,
        )
        const read = (address: string) =>
          address
            .slice(`${redirect}?`.length)
            .split('&')
            .map((pair) => pair.split('='))
        const code = new URL(done).searchParams.get('code')
        for (const fragment of ['', '#', '#_=_']) {
          expect(read(done + fragment).slice(0, 2)).toEqual([
            ['code', code],
            ['state', STATE],
          ])
          expect(read(cancelled + fragment).slice(0, 2)).toEqual([
            ['error', 'access_denied'],
            ['state', STATE],
          ])
        }
      },
    )

    it('takes only its two redirects, with an S256 challenge', async () => {
      const refused: Array<Record<string, string>> = [
        // The Mac's loopback with a challenge: the flows don't mix.
        phone({ redirect: REDIRECT }),
        { redirect: REDIRECT, state: STATE, code_challenge: '' },
        { redirect: REDIRECT, state: STATE, code_challenge_method: 'S256' },
        // No downgrade.
        { redirect: LINK, state: STATE },
        { redirect: SCHEME, state: STATE },
        phone({ code_challenge: '' }),
        phone({ code_challenge: CHALLENGE.slice(1) }),
        phone({ code_challenge: `${CHALLENGE}A` }),
        phone({ code_challenge: `${CHALLENGE.slice(1)}=` }),
        phone({ code_challenge_method: 'plain' }),
        phone({ code_challenge_method: 's256' }),
        phone({ code_challenge_method: '' }),
        { redirect: LINK, state: STATE, code_challenge: CHALLENGE },
        phone({ state: 'short' }),
        ...[
          'https://evil.example/native/connect/done',
          'https://www.sportsline.dev/native/connect/done',
          'https://sportsline.dev.evil.example/native/connect/done',
          'http://sportsline.dev/native/connect/done',
          `${LINK}/`,
          `${LINK}?x=1`,
          `${LINK}#x`,
          'https://sportsline.dev:443/native/connect/done',
          'https://user@sportsline.dev/native/connect/done',
          'https://SPORTSLINE.dev/native/connect/done',
          'https://sportsline.dev/native/connect/../connect/done',
          'sportsline:native/callback',
          'sportsline://native/callback/',
          'sportsline://native/callback?x=1',
          'Sportsline://native/callback',
          'sportsline://callback',
        ].map((redirect) => phone({ redirect })),
      ]
      for (const params of refused) {
        const res = await serve(new Request(connectUrl(params)))
        expect(res.status, JSON.stringify(params)).toBe(400)
        expect(res.headers.get('location')).toBeNull()
        expect(res.headers.getSetCookie()).toEqual([])
      }
      expect(auth.signInCalls).toHaveLength(0)
    })

    it('gives twenty redemptions at once one token', async () => {
      const code = await newCode()
      const all = await Promise.all(
        Array.from({ length: 20 }, () => redeem(code)),
      )
      expect(all.filter((r) => r.status === 200)).toHaveLength(1)
      expect(all.filter((r) => r.status === 400)).toHaveLength(19)
      expect(tokens()).toBe(1)
    })

    it('works for a minute', async () => {
      const early = await newCode()
      vi.setSystemTime(NOW.getTime() + 59_000)
      expect((await redeem(early)).status).toBe(200)

      vi.setSystemTime(NOW)
      const late = await newCode()
      vi.setSystemTime(NOW.getTime() + 61_000)
      expect((await redeem(late)).status).toBe(400)
      expect(tokens()).toBe(1)
    })

    it('spends the code on any attempt, right or wrong', async () => {
      for (const wrong of [
        { code_verifier: 'A'.repeat(43) },
        { code_verifier: 'short' },
        { code_verifier: undefined },
        { code_verifier: CHALLENGE },
        { state: `${STATE}x` },
        { state: undefined },
      ]) {
        const code = await newCode()
        expect((await redeem(code, wrong)).status).toBe(400)
        expect((await redeem(code)).status).toBe(400)
      }
      expect(tokens()).toBe(0)
    })

    it('ties a code to its own sign-in', async () => {
      const other = 'z'.repeat(43)
      const challenge = Buffer.from(
        await crypto.subtle.digest('SHA-256', new TextEncoder().encode(other)),
      ).toString('base64url')
      const mine = await newCode()
      const theirs = await newCode({
        state: 'another-state',
        code_challenge: challenge,
      })
      expect(
        (await redeem(mine, { code_verifier: other, state: 'another-state' }))
          .status,
      ).toBe(400)
      expect((await redeem(theirs)).status).toBe(400)
      expect(tokens()).toBe(0)
    })

    it('answers every code that fails in the same words', async () => {
      const spent = await newCode()
      await redeem(spent)
      const expired = await newCode()
      vi.setSystemTime(NOW.getTime() + 61_000)
      const answers = [
        await redeem('A'.repeat(43)),
        await redeem(spent),
        await redeem(expired),
        await redeem(await newCode(), { code_verifier: 'A'.repeat(43) }),
        await redeem(await newCode(), { state: 'someone-elses' }),
        await redeem('not a code'),
        await post('{not json'),
        await post('null'),
        await post({}),
      ]
      const said = await Promise.all(
        answers.map(async (r) =>
          JSON.stringify([r.status, [...r.headers], await r.text()]),
        ),
      )
      expect(new Set(said).size).toBe(1)
      expect(JSON.parse(said[0])[0]).toBe(400)
      expect(JSON.parse(JSON.parse(said[0])[2])).toEqual({
        error: {
          code: 'invalid_code',
          message: 'This sign-in has expired. Start again.',
        },
      })
    })

    it('completes each sign-in once, whatever became of its code', async () => {
      const complete = async (after: (code: string) => Promise<unknown>) => {
        const made = await signIn(phone())
        await after(codeOf(await made.complete()))
        const again = await made.complete()
        expect(again.status).toBe(400)
        expect(again.headers.get('location')).toBeNull()
      }
      await complete(() => Promise.resolve())
      await complete((code) => redeem(code))
      await complete((code) => redeem(code, { state: 'wrong-state' }))
      // Expired, and Better Auth has since cleared what it may.
      await complete(() => {
        vi.setSystemTime(NOW.getTime() + 90_000)
        sqlite.run(`DELETE FROM verification WHERE expires_at < ${Date.now()}`)
        return Promise.resolve()
      })
    })

    it('gives two completes at once one code', async () => {
      const { complete } = await signIn(phone())
      const both = await Promise.all([complete(), complete()])
      expect(both.map((r) => r.status).sort()).toEqual([302, 400])
      expect(codes()).toBe(1)
    })

    it('can’t redeem Better Auth’s own rows', async () => {
      sqlite.run(
        `INSERT INTO verification (id,identifier,value,expires_at) VALUES ('ba','auth-state:${'s'.repeat(43)}','{}',${Date.now() + 60_000})`,
      )
      const before = sqlite.query('SELECT * FROM verification').all()
      for (const code of ['s'.repeat(43), `auth-state:${'s'.repeat(43)}`])
        expect((await redeem(code)).status).toBe(400)
      expect(sqlite.query('SELECT * FROM verification').all()).toEqual(before)
    })

    it('tells the app when Google is cancelled, issuing nothing', async () => {
      const { complete } = await signIn(phone({ redirect: SCHEME }))
      const res = await complete('?error=access_denied')
      expect(res.headers.get('location')).toBe(
        `${SCHEME}?error=access_denied&state=${STATE}&end=1`,
      )
      expect(codes()).toBe(0)
    })

    it('needs a session made by this sign-in', async () => {
      const { complete } = await signIn(
        phone(),
        () => new Date(NOW.getTime() - 60_000),
      )
      const back = new URL((await complete()).headers.get('location')!)
      expect(back.searchParams.get('error')).toBe('access_denied')
      expect(back.searchParams.has('code')).toBe(false)
      expect(codes()).toBe(0)
    })

    it('refuses a Viewer deleted before the code is redeemed', async () => {
      sqlite.run(
        "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u9','Gone','g@example.com',1,0,0)",
      )
      const { pending } = await signIn(phone())
      auth.sessions.set('gone', { userId: 'u9', createdAt: new Date() })
      const code = codeOf(
        await serve(
          new Request(`${BASE}/native/connect/complete`, {
            headers: { cookie: `${pending}; session=gone` },
          }),
        ),
      )
      sqlite.run("DELETE FROM user WHERE id = 'u9'")
      const res = await redeem(code)
      expect(res.status).toBe(400)
      expect(((await res.json()) as any).error.code).toBe('invalid_code')
      expect(tokens()).toBe(0)
      expect(auth.reported).toEqual([])
    })

    it('shares the ten devices with Macs, retiring one only when redeemed', async () => {
      const working = () =>
        count('SELECT count(*) n FROM api_tokens WHERE revoked_at IS NULL')
      for (let i = 0; i < connect.MAX_DEVICES; i++) {
        vi.setSystemTime(NOW.getTime() + i * 1_000)
        await (await signIn()).complete()
      }
      const oldest = sqlite
        .query('SELECT id FROM api_tokens ORDER BY created_at LIMIT 1')
        .get() as { id: string }
      const code = await newCode()
      expect(
        count('SELECT count(*) n FROM api_tokens WHERE revoked_at NOT NULL'),
      ).toBe(0)
      expect((await redeem(code)).status).toBe(200)
      expect(working()).toBe(connect.MAX_DEVICES)
      expect(
        sqlite.query('SELECT id FROM api_tokens WHERE revoked_at NOT NULL').all(),
      ).toEqual([oldest])
    })

    it('takes only a small JSON POST, and no notice of cookies', async () => {
      const get = await serve(new Request(`${BASE}/native/connect/token`))
      expect(get.status).toBe(405)
      expect(get.headers.get('allow')).toBe('POST')
      for (const type of ['text/plain', 'application/x-www-form-urlencoded'])
        expect(
          (await post({}, { headers: { 'content-type': type } })).status,
        ).toBe(415)
      expect((await post({ code: 'x'.repeat(2_048) })).status).toBe(413)

      const { complete, pending } = await signIn(phone())
      const code = codeOf(await complete())
      const cookies = {
        headers: {
          'content-type': 'application/json; charset=utf-8',
          cookie: `${pending}; session=whoever`,
        },
      }
      const wrong = await post({ code: 'A'.repeat(43) }, cookies)
      expect(wrong.status).toBe(400)
      const res = await post(
        { code, code_verifier: VERIFIER, state: STATE },
        cookies,
      )
      expect(res.status).toBe(200)
      expect(res.headers.get('set-cookie')).toBeNull()
    })

    it('limits redemptions per address, and works without the limiter', async () => {
      const keys: Array<string> = []
      let success = false
      const limited = {
        ...env,
        SIGN_IN_LIMIT: {
          limit: ({ key }: { key: string }) => {
            keys.push(key)
            return Promise.resolve({ success })
          },
        },
      } as CloudflareEnv
      const from = {
        headers: {
          'content-type': 'application/json',
          'cf-connecting-ip': '203.0.113.7',
        },
      }
      const code = await newCode()
      const body = { code, code_verifier: VERIFIER, state: STATE }
      const res = await post(body, from, limited)
      expect(res.status).toBe(429)
      expect(res.headers.get('retry-after')).toBe('60')
      expect(keys).toEqual(['203.0.113.7'])
      // Refused before the code was looked at: it still works after.
      success = true
      expect((await post(body, from, limited)).status).toBe(200)

      const broken = {
        ...env,
        SIGN_IN_LIMIT: { limit: () => Promise.reject(new Error('down')) },
      } as unknown as CloudflareEnv
      const next = { ...body, code: await newCode() }
      expect((await post(next, from, broken)).status).toBe(200)
      expect(auth.reported).toHaveLength(1)
    })

    it('gives a phone its own 180 requests a minute, and always lets it sign out', async () => {
      const { token } = (await (await redeem(await newCode())).json()) as {
        token: string
      }
      const call = async (method: string, path: string, key?: string) =>
        (
          await serveApiV1(
            new Request(`${BASE}/api/v1${path}`, {
              method,
              headers: {
                authorization: `Bearer ${token}`,
                ...(key ? { 'idempotency-key': key } : {}),
              },
            }),
            env,
          )
        ).status
      // Actions without a key are counted, then refused.
      for (let i = 0; i < 60; i++)
        expect(await call('POST', '/read-marker')).toBe(400)
      expect(await call('POST', '/read-marker')).toBe(429)
      for (let i = 0; i < 119; i++) expect(await call('GET', '/games')).toBe(200)
      expect(await call('GET', '/games')).toBe(429)

      // Out of requests, another phone can still sign in with its own...
      const other = await redeem(await newCode())
      expect(other.status).toBe(200)
      // ...and this one can still sign itself out, for good.
      expect(await call('POST', '/sign-out', 'sign-out-1')).toBe(204)
      expect(await call('GET', '/games')).toBe(401)
    })

    it('has a /done page that repeats nothing from its address', async () => {
      const plain = await serve(new Request(LINK))
      const full = await serve(
        new Request(
          `${LINK}?code=SECRETCODE&state=SECRETSTATE&x=<script>alert(1)</script>#frag`,
        ),
      )
      const html = await full.text()
      expect(full.status).toBe(200)
      expect(full.headers.get('referrer-policy')).toBe('no-referrer')
      expect(html).toContain('Return to the Sportsline app')
      expect(html).toBe(await plain.text())
    })

    it('reads a cookie from before this as a Mac’s, and rejects a mixed one', async () => {
      const seal = async (pending: Record<string, unknown>) => {
        const key = await crypto.subtle.importKey(
          'raw',
          new TextEncoder().encode(`native-connect:${env.BETTER_AUTH_SECRET}`),
          { name: 'HMAC', hash: 'SHA-256' },
          false,
          ['sign'],
        )
        const body = Buffer.from(JSON.stringify(pending))
        const signature = await crypto.subtle.sign('HMAC', key, body)
        return `${body.toString('base64url')}.${Buffer.from(signature).toString('base64url')}`
      }
      const request = () => ({
        id: crypto.randomUUID(),
        redirect: REDIRECT,
        state: STATE,
        name: 'Mac',
        at: Date.now(),
      })
      auth.sessions.set('s', { userId: 'u1', createdAt: new Date() })
      const finish = async (pending: Record<string, unknown>) =>
        serve(
          new Request(`${BASE}/native/connect/complete`, {
            headers: {
              cookie: `sl_native_connect=${await seal(pending)}; session=s`,
            },
          }),
        )
      const mac = await finish(request())
      expect(
        new URL(mac.headers.get('location')!).searchParams.get('token'),
      ).toMatch(/^sl_/)
      for (const mixed of [
        { ...request(), challenge: CHALLENGE },
        { ...request(), redirect: LINK },
        { ...request(), redirect: SCHEME, challenge: 'short' },
      ])
        expect((await finish(mixed)).status).toBe(400)
    })
  })
})
