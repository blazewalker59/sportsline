/**
 * Reactions over /api/v1 (docs/api-v1.md), end to end on the real
 * migrations (Bun's in-memory SQLite): a Timeline page's and a Game's items
 * carry the tallies the web's Timeline shows, `/reactions` is the web's
 * Reactions screen, and POST /reactions answers the item's Reactions when
 * asked to. Every answer is held to the web's server function. Bun only.
 */

import { beforeAll, describe, expect, it, vi } from 'vitest'
import { runWithStartContext } from '@tanstack/start-storage-context'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { CloudflareEnv } from '@/lib/db'
import type * as Db from '@/lib/db'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import {
  gameDetailSchema,
  itemReactionsSchema,
  myReactionsSchema,
  timelinePageSchema,
} from '@/lib/api/schemas'

type ServerFn = (opts: { data?: unknown }) => Promise<{
  result?: unknown
  error?: unknown
}>
type Sqlite = Awaited<ReturnType<typeof sqliteDb>>['sqlite']

const state = vi.hoisted(() => ({ db: null as unknown }))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
  getDb: () => state.db,
  getCloudflareEnv: () => env,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: () => Promise.resolve(),
  isAdmin: () => false,
}))
vi.mock('@/lib/auth/server', () => ({
  getAuth: () => ({
    api: {
      getSession: ({ headers }: { headers: Headers }) =>
        Promise.resolve(
          headers.get('cookie') === 'session=good'
            ? { user: { id: 'u1', name: 'Viewer', email: 'v@example.com' } }
            : null,
        ),
    },
  }),
}))

const BASE = 'https://sportsline.dev'
const DAY = '2026-10-17'
const env = {
  DB: {},
  VIEWER_SYNC: {
    idFromName: (id: string) => id,
    get: () => ({
      start: () => Promise.resolve(),
      hitRate: () => Promise.resolve(0),
    }),
  },
} as unknown as CloudflareEnv

const cookie = { cookie: 'session=good' }
let token = ''
let sqlite: Sqlite

async function asWeb(fn: ServerFn, data?: unknown) {
  const { serverRequestContext } = await import('@/lib/db')
  const out = await runWithStartContext(
    {
      getRouter: () => ({}) as never,
      request: new Request(`${BASE}/`),
      startOptions: {},
      contextAfterGlobalMiddlewares: {},
      executedRequestMiddlewares: new Set(),
      handlerType: 'serverFn',
    },
    () =>
      serverRequestContext.run({ headers: new Headers(cookie), env }, () =>
        fn({ data }),
      ),
  )
  expect(out.error).toBeUndefined()
  return out.result
}

async function provider(module: 'reactions' | 'timeline' | 'games') {
  const paths = {
    // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
    reactions: () => import('@/lib/reactions/server?tss-serverfn-split'),
    // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
    timeline: () => import('@/lib/timeline/server?tss-serverfn-split'),
    // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
    games: () => import('@/lib/games/server?tss-serverfn-split'),
  }
  return (await paths[module]()) as Record<string, ServerFn>
}

describe.skipIf(!isBun)('Reactions over /api/v1', () => {
  let serveApiV1: typeof ServeApiV1
  const get = async (path: string) => {
    const res = await serveApiV1(
      new Request(`${BASE}/api/v1${path}`, {
        headers: { authorization: `Bearer ${token}` },
      }),
      env,
    )
    expect(res.status).toBe(200)
    return res.json() as Promise<unknown>
  }
  const react = (
    body: unknown,
    { prefer, key = crypto.randomUUID() }: { prefer?: string; key?: string },
  ) =>
    serveApiV1(
      new Request(`${BASE}/api/v1/reactions`, {
        method: 'POST',
        headers: {
          authorization: `Bearer ${token}`,
          'idempotency-key': key,
          'content-type': 'application/json',
          ...(prefer ? { prefer } : {}),
        },
        body: JSON.stringify(body),
      }),
      env,
    )
  const timeline = async () =>
    timelinePageSchema.parse(
      await get(
        `/timeline?sportsDay=${DAY}&follows=league:nfl&includeRoutine=1`,
      ),
    )

  beforeAll(async () => {
    const fresh = await sqliteDb()
    sqlite = fresh.sqlite
    state.db = fresh.db
    const run = (sql: string) => sqlite.run(sql)
    run(`INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES
      ('u1','Viewer','v@example.com',1,0,0),('u2','Two','2@example.com',1,0,0),
      ('u3','Three','3@example.com',1,0,0)`)
    run(`INSERT INTO teams (id, league, name, abbreviation) VALUES
      ('tm_a','nfl','A','A'),('tm_b','nfl','B','B'),('tm_c','nfl','C','C'),('tm_d','nfl','D','D')`)
    run(`INSERT INTO games (id, league, sports_day, starts_at, status, away_team_id, home_team_id, updated_at) VALUES
      ('gm_1','nfl','${DAY}','${DAY}T17:00:00Z','live','tm_a','tm_b',''),
      ('gm_2','nfl','${DAY}','${DAY}T17:00:00Z','live','tm_c','tm_d','')`)
    const item = (id: string, game: string, seq: number) =>
      `('${id}','${game}','${id}','nfl','${DAY}','${game === 'gm_1' ? 'tm_a' : 'tm_c'}','${game === 'gm_1' ? 'tm_b' : 'tm_d'}','play',${seq},'${DAY}T18:${String(seq).padStart(2, '0')}:00Z','Q1',0,0,'${id}','scoring','active','[]')`
    run(`INSERT INTO timeline_items (id, game_id, item_key, league, sports_day, away_team_id, home_team_id, kind, sequence, occurred_at, segment_label, away_score, home_score, description, significance, status, players) VALUES
      ${item('it_1', 'gm_1', 1)}, ${item('it_2', 'gm_1', 2)}, ${item('it_3', 'gm_2', 3)}`)
    run(`INSERT INTO reactions (item_id, viewer_id, emoji, created_at) VALUES
      ('it_1','u1','🔥','${DAY}T18:10:00Z'),('it_1','u2','🔥','${DAY}T18:11:00Z'),
      ('it_1','u3','😱','${DAY}T18:12:00Z'),('it_3','u2','🐐','${DAY}T18:13:00Z')`)
    const { createToken } = await import('@/lib/agents/tokens')
    token = (
      await createToken(
        fresh.db as never,
        'u1',
        'Mac',
        ['read', 'account'],
        new Date(),
        'device',
      )
    ).token
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
  })

  it('puts each Timeline item’s Reactions on it, as the web’s Timeline shows them', async () => {
    const page = await timeline()
    const byId = Object.fromEntries(page.items.map((i) => [i.id, i.reactions]))
    expect(byId).toEqual({
      it_1: {
        counts: [
          { emoji: '🔥', count: 2 },
          { emoji: '😱', count: 1 },
        ],
        mine: '🔥',
      },
      it_2: { counts: [], mine: null },
      it_3: { counts: [{ emoji: '🐐', count: 1 }], mine: null },
    })

    // The tallies the web's ReactionsProvider reads, item by item.
    const tallies = (await asWeb(
      (await provider('reactions')).getReactions_createServerFn_handler,
      { sportsDay: DAY },
    )) as Record<string, unknown>
    for (const i of page.items)
      expect(i.reactions).toEqual(tallies[i.id] ?? { counts: [], mine: null })

    // And the web's own Timeline page is the same, less the tallies: the
    // web reads those once per Sports Day (above), not again per page.
    const web = await asWeb(
      (await provider('timeline')).getTimeline_createServerFn_handler,
      { sportsDay: DAY, follows: 'league:nfl', includeRoutine: true },
    )
    expect(web).toEqual({
      ...page,
      items: page.items.map(({ reactions: _reactions, ...item }) => item),
    })
  })

  it('reads Reactions once for a web Timeline, and once more per page for /api/v1', async () => {
    const reads: Array<string> = []
    const prepare = sqlite.prepare.bind(sqlite) as (sql: string) => unknown
    const spy = vi.spyOn(sqlite, 'prepare').mockImplementation(((
      sql: string,
    ) => {
      if (/from "reactions"/i.test(sql)) reads.push(sql)
      return prepare(sql)
    }) as never)
    try {
      const counted = async (read: () => Promise<unknown>) => {
        reads.length = 0
        await read()
        return reads.length
      }
      // The web: its Timeline page reads no Reactions…
      expect(
        await counted(async () =>
          asWeb(
            (await provider('timeline')).getTimeline_createServerFn_handler,
            { sportsDay: DAY, follows: 'league:nfl', includeRoutine: true },
          ),
        ),
      ).toBe(0)
      // …its Sports Day's tallies are one query.
      expect(
        await counted(async () =>
          asWeb(
            (await provider('reactions')).getReactions_createServerFn_handler,
            { sportsDay: DAY },
          ),
        ),
      ).toBe(1)
      // /api/v1 carries them on the page: one query (per 80 items).
      expect(await counted(timeline)).toBe(1)
    } finally {
      spy.mockRestore()
    }
  })

  it('puts them on Game Detail’s items too, only that Game’s', async () => {
    const raw = await get('/games/gm_1')
    const detail = gameDetailSchema.parse(raw)
    expect(detail.items.map((i) => [i.id, i.reactions?.counts.length])).toEqual(
      [
        ['it_1', 2],
        ['it_2', 0],
      ],
    )
    const web = await asWeb(
      (await provider('games')).getGameDetail_createServerFn_handler,
      { gameId: 'gm_1' },
    )
    expect(raw).toEqual(web)
  })

  it('answers 204 to a Reaction, as before, unless asked for the result', async () => {
    const plain = await react({ itemId: 'it_2', emoji: '👏' }, {})
    expect(plain.status).toBe(204)
    expect(await plain.text()).toBe('')

    const changed = await react(
      { itemId: 'it_1', emoji: '😱' },
      { prefer: 'respond-async, return=representation' },
    )
    expect(changed.status).toBe(200)
    expect(itemReactionsSchema.parse(await changed.json())).toEqual({
      counts: [
        { emoji: '😱', count: 2 },
        { emoji: '🔥', count: 1 },
      ],
      mine: '😱',
    })

    const cleared = await react(
      { itemId: 'it_1', emoji: null },
      { prefer: 'return=representation' },
    )
    expect(await cleared.json()).toEqual({
      counts: [
        { emoji: '🔥', count: 1 },
        { emoji: '😱', count: 1 },
      ],
      mine: null,
    })

    const added = await react(
      { itemId: 'it_3', emoji: '🐐' },
      { prefer: 'return=representation' },
    )
    expect(await added.json()).toEqual({
      counts: [{ emoji: '🐐', count: 2 }],
      mine: '🐐',
    })

    // What the next page read says, item for item.
    const page = await timeline()
    const byId = Object.fromEntries(page.items.map((i) => [i.id, i.reactions]))
    expect(byId.it_1).toEqual({
      counts: [
        { emoji: '🔥', count: 1 },
        { emoji: '😱', count: 1 },
      ],
      mine: null,
    })
    expect(byId.it_2).toEqual({
      counts: [{ emoji: '👏', count: 1 }],
      mine: '👏',
    })
    expect(byId.it_3?.mine).toBe('🐐')

    // An item no one reacted to after a clear: empty, not absent.
    const none = await react(
      { itemId: 'it_2', emoji: null },
      { prefer: 'return=representation' },
    )
    expect(await none.json()).toEqual({ counts: [], mine: null })
  })

  it('replays the first answer, and wants the same Prefer on a retry', async () => {
    const key = crypto.randomUUID()
    const body = { itemId: 'it_2', emoji: '💀' }
    const first = await react(body, { key, prefer: 'return=representation' })
    expect(first.status).toBe(200)
    const again = await react(body, { key, prefer: 'return=representation' })
    expect(again.headers.get('idempotent-replayed')).toBe('true')
    expect(await again.json()).toEqual(await first.json())
    expect((await react(body, { key })).status).toBe(422)
  })

  it('lists the Viewer’s own Reactions as the web’s Reactions screen does', async () => {
    const mine = myReactionsSchema.parse(await get('/reactions'))
    expect(mine.reactions.map((r) => [r.item.id, r.emoji])).toEqual([
      ['it_2', '💀'],
      ['it_3', '🐐'],
    ])
    expect(mine.nextBefore).toBeNull()
    const web = await asWeb(
      (await provider('reactions')).getMyReactions_createServerFn_handler,
      {},
    )
    expect(mine).toEqual(web)
    const older = myReactionsSchema.parse(
      await get(
        `/reactions?before=${encodeURIComponent(mine.reactions[0].reactedAt)}`,
      ),
    )
    expect(older.reactions.map((r) => r.item.id)).toEqual(['it_3'])
  })

  it('reads a page’s Reactions in parts of 80 ids', async () => {
    const { withReactions } = await import('@/lib/reactions/read')
    const ids = Array.from({ length: 170 }, (_, i) => ({ id: `it_x${i}` }))
    const items = [...ids, { id: 'it_3' }]
    const out = await withReactions(state.db as never, 'u1', items)
    expect(out).toHaveLength(171)
    expect(out.at(-1)?.reactions.counts).toEqual([{ emoji: '🐐', count: 2 }])
    expect(out[0].reactions).toEqual({ counts: [], mine: null })
  })
})
