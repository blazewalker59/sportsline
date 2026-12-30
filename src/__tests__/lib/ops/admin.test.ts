/**
 * The admin screen's reads (docs/adr/0018): who gets an answer, that it
 * holds usage and nothing private, and what it costs as accounts grow.
 * Called as the browser calls them, through the Start compiler's provider
 * module, against a real database. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { runWithStartContext } from '@tanstack/start-storage-context'
import { isNotFound } from '@tanstack/react-router'
import { plansOf } from '../../helpers/queryPlans'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'
import type { AccountsPage, OpsHealth, UsageTotals } from '@/lib/ops/server'
// @ts-expect-error The Start compiler's provider split is a query, not a TS path.
import * as provider from '@/lib/ops/server?tss-serverfn-split'
import * as schema from '@/lib/db/schema'
import { createToken } from '@/lib/agents/tokens'
import { readAccounts, readTotals } from '@/lib/ops/usage'

type Opened = Awaited<ReturnType<typeof sqliteDb>>
interface SessionUser {
  id: string
  name: string
  email: string
  emailVerified: boolean
}

const state = vi.hoisted(() => ({
  opened: null as Opened | null,
  env: {} as CloudflareEnv,
  user: null as SessionUser | null,
  asked: [] as Array<{ query?: { disableCookieCache?: boolean } }>,
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.opened?.db,
  getDb: () => state.opened?.db,
  getCloudflareEnv: () => state.env,
}))

// Better Auth finds a session by its cookie alone.
vi.mock('@/lib/auth/server', () => ({
  getAuth: () => ({
    api: {
      getSession: (opts: {
        headers: Headers
        query?: { disableCookieCache?: boolean }
      }) => {
        state.asked.push(opts)
        return Promise.resolve(
          state.user && opts.headers.has('cookie')
            ? { user: state.user }
            : null,
        )
      },
    },
  }),
}))

const status = vi.hoisted(() => ({ set: 200, headers: new Headers() }))
vi.mock('@tanstack/react-start/server', async (original) => ({
  ...(await original<object>()),
  getCookie: () => undefined,
  setResponseStatus: (code: number) => {
    status.set = code
  },
  setResponseHeader: (name: string, value: string) =>
    status.headers.set(name, value),
}))

type ServerFn = (opts: { data?: unknown }) => Promise<{
  result?: unknown
  error?: unknown
}>
const fns = provider as unknown as Record<string, ServerFn>
const READS = [
  'getUsageTotals',
  'getAccounts',
  'getOpsHealth',
  'getSignUpList',
] as const
/** All the screen can change (docs/adr/0023). */
const WRITES = ['addSignUp', 'removeSignUp'] as const

async function call(
  name: string,
  headers: Record<string, string> = { cookie: 'session' },
  data: unknown = {},
) {
  const { serverRequestContext } = await import('@/lib/db')
  return runWithStartContext(
    {
      getRouter: () => ({}) as never,
      request: new Request('https://sportsline.dev/'),
      startOptions: {},
      contextAfterGlobalMiddlewares: {},
      executedRequestMiddlewares: new Set(),
      handlerType: 'serverFn',
    },
    () =>
      serverRequestContext.run(
        { headers: new Headers(headers), env: state.env },
        () => fns[`${name}_createServerFn_handler`]({ data }),
      ),
  )
}

const owner: SessionUser = {
  id: 'owner',
  name: 'Owner',
  email: 'owner@example.com',
  emailVerified: true,
}

const NOW = Date.now()
const HOUR = 3_600_000
const DAY = 24 * HOUR
const iso = (ago: number) => new Date(NOW - ago).toISOString()

/** Everything private an account has, each value marked. */
async function seedPrivate(db: Opened['db']) {
  await db.insert(schema.user).values([
    { ...owner, createdAt: new Date(NOW - 200 * DAY) },
    {
      id: 'u2',
      name: 'Second',
      email: 'second@example.com',
      emailVerified: true,
      createdAt: new Date(NOW - 10 * DAY),
    },
  ])
  await db.insert(schema.session).values({
    id: 's2',
    token: 'PRIVATE-session',
    userId: 'u2',
    ipAddress: 'PRIVATE-ip',
    userAgent: 'PRIVATE-agent',
    createdAt: new Date(NOW - 9 * DAY),
    updatedAt: new Date(NOW - 2 * DAY),
    expiresAt: new Date(NOW + DAY),
  })
  await db.insert(schema.kalshiAccounts).values({
    viewerId: 'u2',
    keyId: 'PRIVATE-key',
    keyType: 'rsa',
    keyCiphertext: 'PRIVATE-ct',
    keyIv: 'PRIVATE-iv',
    scopes: [],
    status: 'error',
    lastError: 'PRIVATE-error',
    connectedAt: iso(0),
  })
  await db.insert(schema.sleeperAccounts).values({
    viewerId: 'u2',
    username: 'PRIVATE-sleeper',
    userId: 'PRIVATE-id',
    status: 'ok',
    connectedAt: iso(0),
  })
  await db.insert(schema.follows).values({
    viewerId: 'u2',
    kind: 'team',
    target: 'PRIVATE-team',
    createdAt: iso(0),
  })
  await db.insert(schema.pushSubscriptions).values({
    endpoint: 'PRIVATE-endpoint',
    viewerId: 'u2',
    p256dh: 'PRIVATE',
    auth: 'PRIVATE',
    createdAt: iso(0),
  })
  await db.insert(schema.apiTokens).values({
    id: 'PRIVATE-token',
    viewerId: 'u2',
    name: 'PRIVATE-device-name',
    tokenHash: 'PRIVATE-hash',
    prefix: 'PRIVATE',
    scopes: ['read'],
    kind: 'device',
    createdAt: iso(DAY),
    lastUsedAt: iso(HOUR),
  })
  await db.insert(schema.jobRuns).values([
    {
      name: 'kalshiPositions:u2-PRIVATE',
      everyMs: 300_000,
      lastStartedAt: iso(0),
      lastOkAt: iso(5 * HOUR),
      lastErrorAt: iso(0),
      lastError: 'Error: Kalshi 404 for /portfolio/x?ticker=KXPRIVATE-26-NYK',
      runs: 9,
      failures: 2,
    },
    { name: 'retention', everyMs: DAY, lastOkAt: iso(HOUR), runs: 3 },
  ])
  await db.insert(schema.errorEvents).values([
    {
      fingerprint: 'kalshi:PRIVATE',
      scope: 'kalshi',
      message:
        'Kalshi 404 for /p?ticker=KXPRIVATE-26DEC28: {"stake":"PRIVATE"}',
      count: 500,
      firstAt: iso(30 * DAY),
      lastAt: iso(HOUR),
      context: {
        viewerId: 'PRIVATE',
        path: '/teams/PRIVATE',
        what: 'PRIVATE',
        step: 'prices',
        stack:
          'Error: PRIVATE\n    at read (index.js:1:2)\nparams: PRIVATE,$250',
      },
    },
    {
      fingerprint: 'push:x',
      scope: 'push',
      message: 'APNs 410 Unregistered from api.push.apple.com',
      count: 6,
      firstAt: iso(DAY),
      lastAt: iso(HOUR),
    },
    {
      fingerprint: 'old',
      scope: 'espn',
      message: 'ESPN 500',
      count: 1,
      firstAt: iso(9 * DAY),
      lastAt: iso(9 * DAY),
    },
  ])
}

describe.skipIf(!isBun)('the admin screen’s reads', () => {
  let db: Opened['db']

  beforeEach(async () => {
    state.opened = await sqliteDb()
    db = state.opened.db
    state.user = null
    state.asked = []
    status.set = 200
    status.headers = new Headers()
    state.env = {
      DB: {},
      ADMIN_EMAILS: 'owner@example.com',
      LIVE_HUB: {
        idFromName: (n: string) => n,
        get: () => ({ openSockets: () => Promise.resolve(3) }),
      },
    } as unknown as CloudflareEnv
    vi.spyOn(console, 'error').mockImplementation(() => undefined)
  })
  afterEach(() => void vi.restoreAllMocks())

  /** Each read, refused as something that isn't there. */
  async function expectNothing(headers?: Record<string, string>) {
    for (const name of READS) {
      status.set = 200
      const { result, error } = await call(name, headers)
      expect(result, name).toBeUndefined()
      expect(isNotFound(error), name).toBe(true)
      expect(JSON.stringify(error), name).toBe('{"isNotFound":true}')
      expect(status.set, name).toBe(404)
    }
    for (const name of WRITES) {
      const { error } = await call(name, headers, { email: 'x@example.com' })
      expect(isNotFound(error), name).toBe(true)
    }
    expect(await db.select().from(schema.signUpList)).toEqual([])
  }

  it('answers the owner, uncached and unindexed', async () => {
    state.user = owner
    await seedPrivate(db)
    for (const name of READS) {
      const { result, error } = await call(name)
      expect(error, name).toBeUndefined()
      expect(result, name).toBeTruthy()
    }
    expect(status.headers.get('cache-control')).toBe('private, no-store')
    expect(status.headers.get('x-robots-tag')).toBe('noindex')
    // An ended session is out at once: never by the cookie cache.
    expect(state.asked.every((a) => a.query?.disableCookieCache)).toBe(true)
  })

  it('lets the owner add to the sign-up list and take off it', async () => {
    state.user = owner
    const cookie = { cookie: 'session' }
    const email = 'Friend@example.com'
    expect((await call('addSignUp', cookie, { email })).result).toEqual([
      { email, joined: false },
    ])
    expect((await call('removeSignUp', cookie, { email })).result).toEqual([])
  })

  it('knows the owner’s email in any case', async () => {
    state.user = { ...owner, email: 'Owner@Example.COM' }
    expect((await call('getUsageTotals')).result).toBeTruthy()
  })

  it.each<[string, SessionUser | null]>([
    ['signed out', null],
    ['a second account', { ...owner, id: 'u2', email: 'second@example.com' }],
    ['the owner’s email, unverified', { ...owner, emailVerified: false }],
    [
      'a lookalike that lower-cases into it',
      { ...owner, email: 'owner@example.com'.replace('e', 'E\u0301') },
    ],
    ['a longer address', { ...owner, email: 'owner@example.com.evil.dev' }],
  ])('has nothing for %s', async (_who, user) => {
    state.user = user
    await expectNothing()
  })

  it('has nothing for the owner’s own Agent, Mac or iPhone token', async () => {
    state.user = owner
    await db.insert(schema.user).values(owner)
    const agent = await createToken(db as never, 'owner', 'Claude', ['read'])
    const phone = await createToken(
      db as never,
      'owner',
      'iPhone',
      ['read'],
      new Date(),
      'device',
    )
    for (const { token } of [agent, phone])
      await expectNothing({ authorization: `Bearer ${token}` })
  })

  it('has nothing for anyone while no owner is set', async () => {
    state.user = { ...owner, email: '' }
    state.env = { ...state.env, ADMIN_EMAILS: '' }
    await expectNothing()
  })

  it('never sends anything private', async () => {
    state.user = owner
    await seedPrivate(db)
    const all = await Promise.all(READS.map((name) => call(name)))
    const sent = JSON.stringify(all.map((r) => r.result))
    expect(sent).toContain('second@example.com')
    expect(sent).not.toMatch(/PRIVATE|\$250|u2|sl_/)
  })

  it('says what each account uses, by day', async () => {
    state.user = owner
    await seedPrivate(db)
    const { accounts, next } = (await call('getAccounts'))
      .result as AccountsPage
    expect(next).toBeNull()
    expect(accounts.map((a) => a.name)).toEqual(['Second', 'Owner'])
    const [second, first] = accounts
    expect(second.connections).toEqual({
      kalshi: 'failing',
      espn: 'none',
      sleeper: 'ok',
    })
    expect(second.alerts).toBe(true)
    expect(second.clients.mac).toMatch(/^\d{4}-\d\d-\d\d$/)
    expect(second.active).toBe(second.clients.mac)
    expect(second.clients.web! < second.clients.mac!).toBe(true)
    expect(first).toMatchObject({
      active: null,
      alerts: false,
      clients: { web: null, mac: null, iphone: null, agents: null },
    })
  })

  it('sums up health without naming whose', async () => {
    state.user = owner
    await seedPrivate(db)
    const health = (await call('getOpsHealth')).result as OpsHealth
    expect(health).toMatchObject({ errorKinds: 2, alertKinds: 1, sockets: 3 })
    expect(health.jobs[0]).toMatchObject({
      name: 'kalshiPositions',
      state: 'stale',
      viewers: 1,
      troubled: 1,
      lastError: 'Error: Kalshi 404 for /…',
    })
    expect(health.errors[0]).toMatchObject({
      message: 'Kalshi 404 for /…',
      details: 'step: prices\nread index.js:1:2',
    })
  })

  it('still answers when the LiveHub doesn’t', async () => {
    state.user = owner
    state.env = {
      ...state.env,
      LIVE_HUB: {
        idFromName: (n: string) => n,
        get: () => ({ openSockets: () => Promise.reject(new Error('down')) }),
      },
    } as unknown as CloudflareEnv
    const health = (await call('getOpsHealth')).result as OpsHealth
    expect(health.sockets).toBeNull()
  })
})

describe.skipIf(!isBun)('usage', () => {
  const zone = { timeZone: 'America/New_York' }
  let opened: Opened
  beforeEach(async () => {
    opened = await sqliteDb()
  })

  const account = (id: string, ago = 60 * DAY) =>
    opened.db.insert(schema.user).values({
      id,
      name: id,
      email: `${id}@example.com`,
      createdAt: new Date(NOW - ago),
    })
  const session = (userId: string, made: number, used: number) =>
    opened.db.insert(schema.session).values({
      id: `${userId}-${made}`,
      token: `${userId}-${made}`,
      userId,
      createdAt: new Date(NOW - made),
      updatedAt: new Date(NOW - used),
      expiresAt: new Date(NOW + DAY),
    })
  const token = (
    viewerId: string,
    name: string,
    kind: 'device' | 'agent',
    made: number,
    used: number | null,
  ) =>
    opened.db.insert(schema.apiTokens).values({
      id: `${viewerId}-${name}`,
      viewerId,
      name,
      tokenHash: `${viewerId}-${name}`,
      prefix: 'x',
      scopes: ['read'],
      kind,
      createdAt: iso(made),
      lastUsedAt: used === null ? null : iso(used),
    })
  const read = async (name: string) => {
    const page = await readAccounts(opened.db as never, zone, NOW)
    return page.accounts.find((a) => a.name === name)!
  }

  it('doesn’t count an app’s sign-in as using the web', async () => {
    await account('phone')
    await session('phone', 5 * DAY, 5 * DAY)
    await token('phone', 'iPhone', 'device', 5 * DAY - 30_000, HOUR)
    const phone = await read('phone')
    expect(phone.clients.web).toBeNull()
    expect(phone.clients.iphone).not.toBeNull()
    expect(phone.clients.mac).toBeNull()
    // The same session, used a day later, is the web.
    await opened.db
      .update(schema.session)
      .set({ updatedAt: new Date(NOW - 4 * DAY) })
    expect((await read('phone')).clients.web).not.toBeNull()
  })

  it('doesn’t count an Agent running as its owner being here', async () => {
    await account('bot')
    await token('bot', 'Claude', 'agent', 9 * DAY, HOUR)
    expect(await read('bot')).toMatchObject({ active: null })
    expect((await read('bot')).clients.agents).not.toBeNull()
    expect(await readTotals(opened.db as never, zone, NOW)).toMatchObject({
      active30: 0,
    })
  })

  it('has Alerts off with no device, or with every level off', async () => {
    await account('quiet')
    expect((await read('quiet')).alerts).toBe(false)
    await opened.db.insert(schema.pushSubscriptions).values({
      endpoint: 'e',
      viewerId: 'quiet',
      p256dh: '',
      auth: '',
      createdAt: iso(0),
    })
    expect((await read('quiet')).alerts).toBe(true)
    await opened.db.insert(schema.alertSettings).values({
      viewerId: 'quiet',
      following: 'off',
      predictions: 'off',
      fantasy: 'off',
    })
    expect((await read('quiet')).alerts).toBe(false)
  })

  it('counts each account once, by when it was last seen', async () => {
    await account('a', DAY)
    await account('b', 20 * DAY)
    await account('c', 200 * DAY)
    await session('a', 9 * HOUR, HOUR)
    await token('a', 'Mac', 'device', 8 * DAY, HOUR)
    await session('b', 20 * DAY, 15 * DAY)
    await session('c', 90 * DAY, 60 * DAY)
    const totals: UsageTotals = await readTotals(opened.db as never, zone, NOW)
    expect(totals).toMatchObject({
      accounts: 3,
      joined: 2,
      active7: 1,
      active30: 2,
    })
    expect(totals.weeks).toHaveLength(12)
    expect(totals.weeks.at(-1)!.count).toBe(1)
    expect(totals.weeks.reduce((n, w) => n + w.count, 0)).toBe(2)
  })

  it('pages through every account once, newest first', async () => {
    for (let i = 0; i < 120; i++) await account(`v${i}`)
    const names: Array<string> = []
    let before: number | undefined
    do {
      const page = await readAccounts(
        opened.db as never,
        { ...zone, before },
        NOW,
      )
      names.push(...page.accounts.map((a) => a.name))
      before = page.next ?? undefined
    } while (before !== undefined)
    expect(names).toEqual(Array.from({ length: 120 }, (_, i) => `v${119 - i}`))
  })

  it('looks each account up by index, never scanning a table', async () => {
    await account('a')
    const plans = plansOf(opened.sqlite, 'u.rowid')
    await readAccounts(opened.db as never, zone, NOW)
    const steps = plans()
    expect(steps.length).toBeGreaterThan(8)
    expect(steps.filter((s) => /^SCAN/.test(s))).toEqual([])
    expect(steps.filter((s) => /TEMP B-TREE/.test(s))).toEqual([])
  })

  it('reads only account tables for the totals', async () => {
    const plans = plansOf(opened.sqlite, 'select')
    await readTotals(opened.db as never, zone, NOW)
    const scanned = plans().flatMap((s) => /^SCAN (\w+)/.exec(s)?.[1] ?? [])
    // One row a session, Read Marker or token: they grow with accounts.
    expect(new Set(scanned)).toEqual(
      new Set(['user', 's', 'read_markers', 'api_tokens']),
    )
  })
})
