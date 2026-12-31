/**
 * The reviewer's demo (docs/adr/0027), end to end on the real migrations:
 * what it answers is the contract's, whatever time it is, and nothing in it
 * reaches the network, a secret or the real database. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'
import { hashToken } from '@/lib/agents/tokens'
import { ENTITY_SCHEMAS } from '@/lib/api/entitySchemas'
import { API_SCHEMAS } from '@/lib/api/schemas'
import { API_EXTRA_SCHEMAS } from '@/lib/api/schemasExtras'
import { demoEnv, isDemoToken } from '@/lib/demo/env'
import { serveDemo, signInToDemo } from '@/lib/demo/serve'
import { demoWorld } from '@/lib/demo/world'

const state = vi.hoisted(() => ({ demo: null as unknown }))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: (d1: unknown) => {
    if (d1 !== 'demo') throw new Error('the real database was asked for')
    return state.demo
  },
}))
vi.mock('better-auth/tanstack-start', () => ({
  tanstackStartCookies: () => ({ id: 'none' }),
}))

const SCHEMAS = { ...API_SCHEMAS, ...API_EXTRA_SCHEMAS, ...ENTITY_SCHEMAS }
const START = Date.parse('2027-01-05T02:20:00Z')
const PASSWORD = 'open-sesame'

describe.skipIf(!isBun)('the demo', () => {
  let env: CloudflareEnv
  let sqlite: Awaited<ReturnType<typeof sqliteDb>>['sqlite']
  let errors: ReturnType<typeof vi.spyOn>

  beforeEach(async () => {
    const opened = await sqliteDb()
    state.demo = opened.db
    sqlite = opened.sqlite
    sqlite.run('PRAGMA foreign_keys = ON')
    vi.useFakeTimers({ now: START, toFake: ['Date'] })
    vi.stubGlobal('fetch', () => {
      throw new Error('the demo reached for the network')
    })
    errors = vi.spyOn(console, 'error').mockImplementation(() => undefined)
    env = {
      DB: 'real',
      DEMO_DB: 'demo',
      DEMO_SIGN_IN: `reviewer:${await hashToken(PASSWORD)}`,
      KALSHI_ENCRYPTION_KEY: 'secret',
      KALSHI_SIGN_IN: 'on',
      LIVE_HUB: {
        idFromName: (name: string) => name,
        get: (id: string) => {
          if (id !== 'demo') throw new Error('the real hub was asked for')
          return { hangUp: () => Promise.resolve() }
        },
      },
    } as unknown as CloudflareEnv
  })
  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  async function signIn(password = PASSWORD) {
    const res = await signInToDemo(
      new Request('https://sportsline.dev/native/connect/demo', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ username: 'Reviewer ', password }),
      }),
      env,
    )
    return {
      status: res.status,
      token: ((await res.json()) as { token?: string }).token ?? '',
    }
  }
  let sent = 0
  async function call(token: string, path: string, body?: object) {
    const url = new URL(`https://sportsline.dev/api/v1${path}`)
    const res = await serveDemo(
      new Request(url, {
        method: body ? 'POST' : 'GET',
        headers: {
          authorization: `Bearer ${token}`,
          'idempotency-key': `key-${++sent}-abcdef`,
        },
        ...(body && { body: JSON.stringify(body) }),
      }),
      env,
      url,
    )
    const text = await res.text()
    return { status: res.status, json: text ? JSON.parse(text) : null }
  }

  it('takes only its own user name and password, and can be switched off', async () => {
    expect((await signIn('wrong')).status).toBe(400)
    const { status, token } = await signIn()
    expect(status).toBe(200)
    expect(isDemoToken(`Bearer ${token}`)).toBe(true)
    expect(isDemoToken('Bearer sl_abc')).toBe(false)
    delete env.DEMO_SIGN_IN
    expect((await signIn()).status).toBe(404)
    expect((await call(token, '/viewer')).status).toBe(401)
  })

  it('has none of the Worker’s secrets', () => {
    expect(JSON.stringify(demoEnv(env))).not.toContain('secret')
    expect(demoEnv(env)).not.toHaveProperty('KALSHI_ENCRYPTION_KEY')
  })

  it('fills every screen, in the contract’s shapes, at any hour', async () => {
    const { token } = await signIn()
    for (const hours of [0, 1, 2.9, 7, 11, 16, 24 * 9]) {
      vi.setSystemTime(START + hours * 3_600_000)
      const get = async (path: string, name: keyof typeof SCHEMAS) => {
        const { status, json } = await call(token, path)
        expect(status, `${path} at +${hours}h ${JSON.stringify(json)}`).toBe(
          200,
        )
        const read = SCHEMAS[name].safeParse(json)
        expect(read.error?.issues ?? [], path).toEqual([])
        return json
      }
      const viewer = await get('/viewer', 'viewer.response')
      expect(viewer.demo).toBe(true)
      expect(viewer.follows).toHaveLength(3)

      const games = await get('/games', 'games.response')
      const statuses = games.map((g: { status: string }) => g.status).sort()
      expect(statuses).toEqual(['final', 'live', 'live', 'scheduled'])
      for (const g of games) {
        expect(g.awayTeam.logoUrl).toBeNull()
        await get(`/games/${g.id}`, 'game-detail.response')
      }
      for (const scope of ['all', 'following', 'predictions', 'fantasy']) {
        const page = await get(`/timeline?scope=${scope}`, 'timeline.response')
        expect(page.items.length, scope).toBeGreaterThan(3)
        expect(page.setup).toBeNull()
        // Nothing from the future.
        expect(Date.parse(page.items[0].occurredAt)).toBeLessThanOrEqual(
          Date.now(),
        )
      }
      await get(
        '/timeline/changes?since=0&scope=all',
        'timeline-changes.response' as never,
      )
      await get('/timeline/scopes', 'timeline-scopes.response')
      await get('/outlook?scope=all', 'outlook.response')
      await get('/games/lines?games=gm_demo_basketball', 'game-lines.response')

      const held = await get('/predictions', 'predictions.response')
      const open = held.predictions.filter(
        (p: { status: string }) => p.status === 'open',
      )
      expect(open).toHaveLength(6)
      for (const p of open) expect(p.chance, p.title).toBeGreaterThan(0)
      await get(
        `/predictions/${encodeURIComponent(open[0].id)}`,
        'prediction-detail.response',
      )
      await get('/predictions/record', 'prediction-record.response')
      await get(
        '/predictions/record/summary?range=30d&tz=America/New_York',
        'prediction-record-summary.response',
      )

      const fantasy = await get('/fantasy', 'fantasy.response')
      expect(fantasy.leagues).toHaveLength(2)
      for (const l of fantasy.leagues) {
        expect(l.matchup.mine.score).toBeGreaterThan(0)
        const id = encodeURIComponent(l.id)
        await get(`/fantasy/${id}`, 'fantasy-league.response')
        const race = await get(`/fantasy/${id}/race`, 'fantasy-race.response')
        expect(race.length).toBeGreaterThan(0)
      }
      await get('/connections', 'connections.response')
      await get('/last-night', 'last-night.response')
      await get('/standings/nba', 'standings.response')
      await get('/teams/tm_demo_hch', 'team.response')
      await get('/players/pl_demo_1', 'player.response')
      await get('/players/pl_demo_1/detail', 'player-detail.response')
      await get('/alerts', 'alerts.response')
      await get('/alerts/phone?environment=production', 'phone-alerts.response')
    }
    // Nothing tried the network, or went wrong, along the way.
    expect(errors).not.toHaveBeenCalled()
    expect(sqlite.query('SELECT * FROM error_events').all()).toEqual([])
  })

  it('refuses whatever would reach a real service', async () => {
    const { token } = await signIn()
    const { leagues } = (await call(token, '/fantasy')).json
    const league = encodeURIComponent(leagues[0].id)
    const refused: Array<[string, object?]> = [
      ['/connections/kalshi/sign-in', {}],
      ['/connections/kalshi/key', {}],
      ['/connections/espn', { swid: 'x', espnS2: 'y' }],
      ['/connections/sleeper', { username: 'x' }],
      ['/alerts/phone', { token: 'x' }],
      ['/live-activity/phone', {}],
      ['/predictions/x/cash-out/quote', {}],
      ['/predictions/x/cash-out', {}],
      ['/predictions/x/links'],
      ['/trades'],
      [`/fantasy/${league}/moves`, {}],
      [`/fantasy/${league}/lineup`, {}],
      [`/fantasy/${league}/lineup`],
      [`/fantasy/${league}/players`],
      [`/fantasy/${league}/history`],
      ['/something/new'],
    ]
    for (const [path, body] of refused) {
      const { status, json } = await call(token, path, body)
      expect(status, path).toBe(403)
      expect(json.error.code, path).toBe('demo')
    }
  })

  it('lets them follow, react, disconnect and delete, alone in it', async () => {
    const [a, b] = [await signIn(), await signIn()]
    const page = (await call(a.token, '/timeline?scope=all')).json
    expect(
      (
        await call(a.token, '/reactions', {
          itemId: page.items[0].id,
          emoji: '🔥',
        })
      ).status,
    ).toBe(204)
    expect((await call(a.token, '/fantasy/sync', {})).status).toBe(204)
    const after = await call(a.token, '/connections/espn/disconnect', {})
    expect(after.json.espn).toBeNull()
    expect((await call(b.token, '/fantasy')).json.leagues).toHaveLength(2)
    // Someone else's league isn't theirs to read.
    const theirs = (await call(b.token, '/fantasy')).json.leagues[0].id
    expect(
      (await call(a.token, `/fantasy/${encodeURIComponent(theirs)}`)).status,
    ).toBe(404)

    expect(
      (await call(a.token, '/account/delete', { confirm: 'delete' })).status,
    ).toBe(204)
    expect((await call(a.token, '/viewer')).status).toBe(401)
    expect((await call(b.token, '/viewer')).status).toBe(200)
  })

  it('keeps at most twenty sign-ins', async () => {
    for (let i = 0; i < 23; i++) {
      vi.setSystemTime(START + i * 1000)
      await signIn()
    }
    expect(sqlite.query('SELECT count(*) n FROM user').get()).toEqual({ n: 20 })
  })
})

describe('the demo’s Games', () => {
  it('play the same wherever they’re worked out, and look like Games', () => {
    expect(demoWorld(START)).toEqual(demoWorld(START))
    for (let round = 0; round < 60; round++) {
      // Just before the round ends: as far as these Games get.
      const { games } = demoWorld(
        START - (START % 10_800_000) + round * 10_800_000 - 1000,
      )
      for (const g of games.filter((x) => x.status === 'live')) {
        const total = g.awayScore + g.homeScore
        const [least, most] = g.league === 'nba' ? [140, 280] : [6, 110]
        expect(total, `${g.league} ${round}`).toBeGreaterThan(least)
        expect(total, `${g.league} ${round}`).toBeLessThan(most)
      }
    }
  })
})
