/**
 * Scopes on the server (docs/adr/0013), end to end on the real migrations
 * (Bun's in-memory SQLite): resolveScope reads the same Follows the web
 * built in the browser from its own reads (readViewerState, readPredictions,
 * readFantasyLeagues), `/api/v1/timeline?scope=` answers as the web's
 * server function and as the `follows=` it resolved to, and `/scopes`
 * lists the Viewer's tabs. Bun only.
 */

import { beforeAll, describe, expect, it, vi } from 'vitest'
import { runWithStartContext } from '@tanstack/start-storage-context'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { CloudflareEnv } from '@/lib/db'
import type * as Db from '@/lib/db'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import type { MatchupView } from '@/lib/fantasy/matchup'
import type { TimelineScope } from '@/lib/model/scope'
import type { Follow } from '@/lib/model/timeline'
import {
  apiErrorSchema,
  meSchema,
  scopesSchema,
  timelineChangesSchema,
  timelinePageSchema,
  viewerSchema,
} from '@/lib/api/schemas'
import { coverScope } from '@/lib/model/scope'
import { followsFromParam, followsToParam } from '@/lib/model/timeline'
import { ROW_ITEMS } from '@/lib/model/leagues'

type ServerFn = (opts: { data?: unknown }) => Promise<{
  result?: unknown
  error?: unknown
}>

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
let otherToken = ''

const starter = (espnId: number, playerId: string, isStarter = true) => ({
  espnId,
  playerId,
  name: playerId,
  slot: 'WR',
  slotId: 4,
  positionId: 3,
  starter: isStarter,
  points: 1,
  projected: 1,
  proTeamId: 1,
  injury: null,
  breakdown: [],
})
const MATCHUP: MatchupView = {
  sport: 'football',
  leagueName: 'Office',
  scoringType: 'H2H_POINTS',
  matchupPeriod: 7,
  scoringPeriod: 7,
  mine: {
    teamId: 1,
    name: 'Mine',
    abbrev: 'MINE',
    logo: null,
    record: null,
    score: 1,
    projected: null,
    lineup: [starter(1, 'pl_a'), starter(2, 'pl_bench', false)],
  },
  opponent: {
    teamId: 2,
    name: 'Them',
    abbrev: 'THEM',
    logo: null,
    record: null,
    score: 1,
    projected: null,
    lineup: [starter(3, 'pl_b')],
  },
}

async function asWeb(fn: ServerFn, data?: unknown) {
  const { serverRequestContext } = await import('@/lib/db')
  return runWithStartContext(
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
}

const bearer = (t = token) => ({ authorization: `Bearer ${t}` })
const sorted = (follows: ReadonlyArray<Follow>) =>
  followsToParam(follows).split(',').sort().join(',')

describe.skipIf(!isBun)('Scopes on the server', () => {
  let serveApiV1: typeof ServeApiV1
  const api = async (path: string, t = token) => {
    const res = await serveApiV1(
      new Request(`${BASE}${path}`, { headers: bearer(t) }),
      env,
    )
    return { status: res.status, body: (await res.json()) as unknown }
  }

  beforeAll(async () => {
    const { sqlite, db } = await sqliteDb()
    state.db = db
    const run = (sql: string) => sqlite.run(sql)
    run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','Viewer','v@example.com',1,0,0),('u2','Other','o@example.com',1,0,0)",
    )
    run(`INSERT INTO teams (id, league, name, abbreviation) VALUES
      ('tm_a','nfl','A','A'),('tm_b','nfl','B','B'),
      ('tm_bama','cfb','Alabama','BAMA'),('tm_uga','cfb','Georgia','UGA'),
      ('tm_lsu','cfb','LSU','LSU'),('tm_aub','cfb','Auburn','AUB'),
      ('tm_c','nba','C','C'),('tm_d','nba','D','D')`)
    const game = (id: string, league: string, away: string, home: string) =>
      `('${id}','${league}','${DAY}','${DAY}T17:00:00Z','live','${away}','${home}','')`
    run(`INSERT INTO games (id, league, sports_day, starts_at, status, away_team_id, home_team_id, updated_at) VALUES
      ${game('gm_nfl', 'nfl', 'tm_a', 'tm_b')}, ${game('gm_cfb', 'cfb', 'tm_bama', 'tm_uga')},
      ${game('gm_cfb2', 'cfb', 'tm_lsu', 'tm_aub')}, ${game('gm_nba', 'nba', 'tm_c', 'tm_d')}`)
    const item = (
      id: string,
      gameId: string,
      league: string,
      away: string,
      home: string,
      seq: number,
      significance: string,
      players = '[]',
    ) =>
      `('${id}','${gameId}','${id}','${league}','${DAY}','${away}','${home}','play',${seq},'${DAY}T18:${String(seq).padStart(2, '0')}:00Z','Q1',0,0,'${id}','${significance}','active','${players}')`
    run(`INSERT INTO timeline_items (id, game_id, item_key, league, sports_day, away_team_id, home_team_id, kind, sequence, occurred_at, segment_label, away_score, home_score, description, significance, status, players) VALUES
      ${item('it_nfl_run', 'gm_nfl', 'nfl', 'tm_a', 'tm_b', 1, 'routine')},
      ${item('it_nfl_td', 'gm_nfl', 'nfl', 'tm_a', 'tm_b', 2, 'scoring', '[{"id":"pl_a","name":"A","role":"receiver"}]')},
      ${item('it_cfb_td', 'gm_cfb', 'cfb', 'tm_bama', 'tm_uga', 3, 'scoring')},
      ${item('it_cfb2_td', 'gm_cfb2', 'cfb', 'tm_lsu', 'tm_aub', 4, 'scoring')},
      ${item('it_nba', 'gm_nba', 'nba', 'tm_c', 'tm_d', 5, 'scoring', '[{"id":"pl_b","name":"B","role":"shooter"}]')}`)
    run(`INSERT INTO follows (viewer_id, kind, target, created_at) VALUES
      ('u1','team','tm_b','2026-10-01T00:00:00Z'),('u1','team','tm_uga','2026-10-02T00:00:00Z')`)
    run(
      `INSERT INTO league_settings (viewer_id, league_order, hidden_leagues, updated_at) VALUES ('u1','["nhl","nfl","cfb","mlb","nba","cbb"]','["nba"]','')`,
    )
    const schema = await import('@/lib/db/schema')
    const d = db as never as {
      insert: (t: unknown) => { values: (v: unknown) => Promise<unknown> }
    }
    await d.insert(schema.kalshiAccounts).values({
      viewerId: 'u1',
      keyId: 'key-0001',
      keyType: 'rsa',
      keyCiphertext: 'x',
      keyIv: 'x',
      scopes: ['read'],
      status: 'ok',
      lastError: null,
      connectedAt: `${DAY}T00:00:00Z`,
      syncedAt: `${DAY}T12:00:00Z`,
    })
    const prediction = (id: string, status: string, openedAt: string) => ({
      id,
      viewerId: 'u1',
      marketTicker: `KX-${id}`,
      kind: 'combo',
      side: 'yes',
      title: id,
      contracts: 10,
      cost: 4.5,
      status,
      openedAt,
      updatedAt: openedAt,
    })
    await d
      .insert(schema.predictions)
      .values([
        prediction('pr_open', 'open', `${DAY}T12:00:00Z`),
        prediction('pr_open2', 'open', `${DAY}T13:00:00Z`),
        prediction('pr_settled', 'settled', `${DAY}T11:00:00Z`),
      ])
    const leg = (
      predictionId: string,
      position: number,
      gameId: string | null,
    ) => ({
      predictionId,
      position,
      marketTicker: `KX-${predictionId}-${position}`,
      eventTicker: `KX-${predictionId}`,
      side: 'yes',
      title: 'leg',
      gameId,
    })
    await d
      .insert(schema.predictionLegs)
      .values([
        leg('pr_open', 0, 'gm_cfb2'),
        leg('pr_open', 1, 'gm_nfl'),
        leg('pr_open', 2, null),
        leg('pr_open2', 0, 'gm_nfl'),
        leg('pr_settled', 0, 'gm_nba'),
      ])
    await d.insert(schema.espnAccounts).values({
      viewerId: 'u1',
      swidCiphertext: 'x',
      swidIv: 'x',
      s2Ciphertext: 'x',
      s2Iv: 'x',
      status: 'ok',
      lastError: null,
      connectedAt: `${DAY}T00:00:00Z`,
      syncedAt: `${DAY}T12:00:00Z`,
    })
    await d.insert(schema.fantasyLeagues).values([
      {
        id: 'fl_1',
        viewerId: 'u1',
        sport: 'football',
        leagueId: '123',
        season: 2026,
        teamId: 1,
        name: 'Office',
        matchup: MATCHUP,
        updatedAt: `${DAY}T12:00:00Z`,
      },
    ])
    const { createToken } = await import('@/lib/agents/tokens')
    token = (
      await createToken(
        db as never,
        'u1',
        'Mac',
        ['read'],
        new Date(),
        'device',
      )
    ).token
    otherToken = (
      await createToken(
        db as never,
        'u2',
        'Mac',
        ['read'],
        new Date(),
        'device',
      )
    ).token
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
  })

  const SCOPES: Array<TimelineScope> = [
    'all',
    'following',
    'predictions',
    'fantasy',
    ...ROW_ITEMS,
    'game:gm_cfb2',
  ]

  it.each(['u1', 'u2'])(
    'resolves every Scope as the web built it from its own reads (%s)',
    async (viewerId) => {
      const db = state.db as never
      const viewer = {
        id: viewerId,
        name: 'V',
        email: 'v@example.com',
        image: null,
      }
      const ctx = { db, env, viewer }
      const { resolveScope } = await import('@/lib/timeline/scopes')
      const { readViewerState } = await import('@/lib/viewer/read')
      const { readPredictions, readKalshiConnection } =
        await import('@/lib/kalshi/read')
      const fantasy = await import('@/lib/fantasy/read')
      // What the browser had: /me, the Predictions list, the Fantasy list.
      const me = await readViewerState(ctx)
      const basis = {
        followed: me.follows,
        leagues: me.leagues,
        openPredictions: (await readPredictions(ctx)).filter(
          (p) => p.status === 'open',
        ),
        fantasyLeagues: await fantasy.readFantasyLeagues(ctx),
        kalshiLinked: (await readKalshiConnection(ctx)) !== null,
        fantasyLinked:
          (await fantasy.readEspnConnection(ctx)) !== null ||
          (await fantasy.readSleeperConnection(ctx)) !== null,
      }
      for (const scope of SCOPES) {
        const server = await resolveScope(ctx, scope)
        const browser = coverScope(scope, basis)
        expect(server.setup, scope).toBe(browser.setup)
        expect(sorted(server.follows), scope).toBe(sorted(browser.follows))
      }
    },
  )

  it('reads opt-ins, hidden Leagues and Fantasy Starters on the server', async () => {
    const { resolveScope } = await import('@/lib/timeline/scopes')
    const ctx = {
      db: state.db as never,
      viewer: { id: 'u1', name: 'V', email: 'v@example.com', image: null },
    }
    // All: every visible League but college, which comes in as opt-ins
    // (an open Prediction's Game, a followed Team); NBA is hidden.
    expect(sorted((await resolveScope(ctx, 'all')).follows)).toBe(
      'game:gm_cfb2,league:mlb,league:nfl,league:nhl,team:tm_uga',
    )
    expect(sorted((await resolveScope(ctx, 'predictions')).follows)).toBe(
      'game:gm_cfb2,game:gm_nfl',
    )
    expect((await resolveScope(ctx, 'fantasy')).follows).toEqual([
      { kind: 'fantasy', playerIds: ['pl_a', 'pl_b'] },
    ])
  })

  it('pages a Scope’s Timeline as the follows= it resolved to', async () => {
    for (const scope of [
      'following',
      'all',
      'predictions',
      'fantasy',
      'league:cfb',
    ]) {
      const byScope = await api(
        `/api/v1/timeline?sportsDay=${DAY}&scope=${scope}&includeRoutine=true`,
      )
      expect(byScope.status, scope).toBe(200)
      const page = timelinePageSchema.parse(byScope.body)
      expect(page.scope).toBe(scope)
      expect(page.setup).toBeNull()
      const byFollows = timelinePageSchema.parse(
        (
          await api(
            `/api/v1/timeline?sportsDay=${DAY}&follows=${encodeURIComponent(page.follows)}&includeRoutine=true`,
          )
        ).body,
      )
      expect(byFollows.scope).toBeNull()
      expect(byFollows.items, scope).toEqual(page.items)
    }
    const following = timelinePageSchema.parse(
      (
        await api(
          `/api/v1/timeline?sportsDay=${DAY}&scope=following&includeRoutine=1`,
        )
      ).body,
    )
    expect(following.items.map((i) => i.id)).toEqual([
      'it_cfb_td',
      'it_nfl_td',
      'it_nfl_run',
    ])
    expect(sorted(followsFromParam(following.follows))).toBe(
      'team:tm_b,team:tm_uga',
    )
  })

  it('answers the same as the web app’s server function', async () => {
    const provider = (await import(
      // @ts-expect-error The Start compiler's provider split is a query, not a TS path.
      '@/lib/timeline/server?tss-serverfn-split'
    )) as Record<string, ServerFn>
    for (const scope of [
      'all',
      'following',
      'predictions',
      'fantasy',
      'league:nfl',
    ]) {
      const web = await asWeb(provider.getTimeline_createServerFn_handler, {
        sportsDay: DAY,
        scope,
        includeRoutine: true,
      })
      expect(web.error, scope).toBeUndefined()
      const native = await api(
        `/api/v1/timeline?sportsDay=${DAY}&scope=${scope}&includeRoutine=true`,
      )
      // Only /api/v1 carries each item's Reactions.
      const page = native.body as { items: Array<{ reactions?: unknown }> }
      expect(
        {
          ...page,
          items: page.items.map(({ reactions: _reactions, ...item }) => item),
        },
        scope,
      ).toEqual(web.result)
    }
  })

  it('says what a Scope still needs, with nothing in it', async () => {
    for (const [scope, setup] of [
      ['following', 'following'],
      ['predictions', 'predictions'],
      ['fantasy', 'fantasy'],
    ]) {
      const page = timelinePageSchema.parse(
        (
          await api(
            `/api/v1/timeline?sportsDay=${DAY}&scope=${scope}`,
            otherToken,
          )
        ).body,
      )
      expect(page).toMatchObject({ items: [], setup, follows: '' })
    }
  })

  it('keeps follows= working, and wants one of the two', async () => {
    const old = timelinePageSchema.parse(
      (await api(`/api/v1/timeline?sportsDay=${DAY}&follows=league:nfl`)).body,
    )
    expect(old.items.map((i) => i.id)).toEqual(['it_nfl_td'])
    expect(old).toMatchObject({
      follows: 'league:nfl',
      scope: null,
      setup: null,
    })

    for (const query of [
      '',
      '&scope=all&follows=league:nfl',
      '&scope=nfl',
      '&scope=league:xfl',
    ]) {
      const res = await api(`/api/v1/timeline?sportsDay=${DAY}${query}`)
      expect(res.status, query).toBe(400)
      expect(apiErrorSchema.parse(res.body).error.code).toBe('bad_request')
    }
  })

  it('splits /me: /viewer is the shared part, with the tabs', async () => {
    const res = await api('/api/v1/viewer')
    expect(res.status).toBe(200)
    const viewer = viewerSchema.parse(res.body)
    const me = meSchema.parse((await api('/api/v1/me')).body)
    // /me is untouched, web preferences and all (deprecated for native).
    expect(me).toHaveProperty('firstRunDone')
    expect(viewer).toEqual({
      viewer: me.viewer,
      follows: me.follows,
      readAt: me.readAt,
      leagues: me.leagues,
      priceDisplay: me.priceDisplay,
      scopes: (await api('/api/v1/timeline/scopes')).body,
    })
    expect(viewer).not.toHaveProperty('firstRunDone')
    expect(viewer).not.toHaveProperty('isAdmin')
  })

  it('sends each item’s headline and summary', async () => {
    const page = timelinePageSchema.parse(
      (
        await api(
          `/api/v1/timeline?sportsDay=${DAY}&scope=league:nfl&includeRoutine=1`,
        )
      ).body,
    )
    const td = page.items.find((i) => i.id === 'it_nfl_td')
    expect(td).toMatchObject({ headline: 'Score', summary: null })
    expect(page.items.find((i) => i.id === 'it_nfl_run')?.headline).toBeNull()
  })

  it('lists the Viewer’s tabs and League row', async () => {
    const mine = scopesSchema.parse((await api('/api/v1/timeline/scopes')).body)
    expect(mine.default).toBe('following')
    expect(mine.tabs).toEqual([
      { tab: 'following', scope: 'following', label: 'Following', setup: null },
      { tab: 'all', scope: 'all', label: 'All', setup: null },
      {
        tab: 'predictions',
        scope: 'predictions',
        label: 'Predictions',
        setup: null,
      },
      { tab: 'fantasy', scope: 'fantasy', label: 'Fantasy', setup: null },
    ])
    expect(mine.leagues.map((l) => l.scope)).toEqual([
      'league:nhl',
      'league:nfl',
      'league:cfb',
      'league:mlb',
      'league:cbb',
    ])
    expect(mine.leagues[1]).toEqual({
      scope: 'league:nfl',
      league: 'nfl',
      label: 'NFL',
    })

    const theirs = scopesSchema.parse(
      (await api('/api/v1/timeline/scopes', otherToken)).body,
    )
    expect(theirs.default).toBe('all')
    expect(theirs.tabs.map((t) => t.setup)).toEqual([
      'following',
      null,
      'predictions',
      'fantasy',
    ])
  })

  it('answers /timeline/changes since a cursor, for a Scope', async () => {
    const db = state.db as never as {
      insert: (t: unknown) => { values: (v: unknown) => Promise<unknown> }
    }
    const { timelineChanges } = await import('@/lib/db/schema')
    const change = (kind: string, targetId: string, gameId: string) => ({
      kind,
      targetId,
      gameId,
      sportsDay: DAY,
      changedAt: `${DAY}T18:30:00Z`,
    })
    await db
      .insert(timelineChanges)
      .values([
        change('upsert', 'it_nfl_td', 'gm_nfl'),
        change('upsert', 'it_nba', 'gm_nba'),
        change('game', 'gm_nfl', 'gm_nfl'),
        change('remove', 'it_gone', 'gm_nfl'),
      ])
    const page = timelinePageSchema.parse(
      (await api(`/api/v1/timeline?sportsDay=${DAY}&scope=following`)).body,
    )
    expect(page.cursor).toBe(4)

    const res = await api(
      '/api/v1/timeline/changes?since=0&scope=following&includeRoutine=1',
    )
    expect(res.status).toBe(200)
    const answer = timelineChangesSchema.parse(res.body)
    expect(answer).toMatchObject({ cursor: 4, more: false, reset: false })
    // Following covers tm_b's Game: its play and scoreboard, and the removal.
    expect(answer.changes.map((c) => [c.seq, c.type])).toEqual([
      [1, 'upsert'],
      [3, 'game'],
      [4, 'remove'],
    ])
    const later = timelineChangesSchema.parse(
      (await api('/api/v1/timeline/changes?since=3')).body,
    )
    expect(later.changes.map((c) => c.seq)).toEqual([4])
    const paged = timelineChangesSchema.parse(
      (await api('/api/v1/timeline/changes?since=0&limit=2')).body,
    )
    expect(paged).toMatchObject({ cursor: 2, more: true })

    for (const query of [
      '',
      '?since=-1',
      '?since=x',
      '?since=0&scope=all&follows=league:nfl',
    ]) {
      expect(
        (await api(`/api/v1/timeline/changes${query}`)).status,
        query,
      ).toBe(400)
    }
  })
})
