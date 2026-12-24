/**
 * The native app's "Sign in with browser" (/native/connect), in process:
 * the real migrations on Bun's in-memory SQLite and Requests. Better Auth
 * is a stand-in: signInSocial hands back a Google URL and its state
 * cookie; a session is the cookie `session=<id>` of a row in `sessions`.
 * Bun only.
 */

import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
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
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => auth.db,
  getDb: () => auth.db,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: () => Promise.resolve(),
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

  beforeAll(async () => {
    const { sqlite, db } = await sqliteDb()
    auth.db = db
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','Viewer','v@example.com',1,0,0)",
    )
    connect = await import('@/lib/native/connect')
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
  })

  beforeEach(() => {
    auth.signInCalls.length = 0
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
      const { apiTokens } = await import('@/lib/db/schema')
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
      }

      const res = await (await signIn()).complete()
      expect(res.status).toBe(302)
      const token = new URL(res.headers.get('location')!).searchParams.get(
        'token',
      )
      const after = await live()
      expect(after).toHaveLength(connect.MAX_DEVICES)
      expect(after.map((r) => r.id)).not.toContain(stalest)
      // The new one (last_used_at NULL) is still signed in.
      const fresh = after.find((r) => r.lastUsedAt === null)
      expect(fresh).toBeDefined()
      expect(token?.startsWith(fresh!.prefix)).toBe(true)
    })
  })
})
