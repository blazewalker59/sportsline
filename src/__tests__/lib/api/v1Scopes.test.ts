/**
 * Scopes on the server (docs/adr/0013), end to end on the real migrations
 * (Bun's in-memory SQLite): resolveScope reads the same Follows the web
 * built in the browser from its own reads (readViewerState, readPredictions,
 * readFantasyLeagues), `/api/v1/timeline?scope=` answers as the web's
 * server function and as exactly what its resolved Follows cover, and `/scopes`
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
import type { Follow, GameSummary, TimelineItem } from '@/lib/model/timeline'
import type { PredictionView } from '@/lib/kalshi/read'
import type { FantasyLeagueView } from '@/lib/fantasy/read'
import {
  apiErrorSchema,
  gamesSchema,
  meSchema,
  scopesSchema,
  timelineChangesSchema,
  timelinePageSchema,
  timelineStakesSchema,
  viewerSchema,
} from '@/lib/api/schemas'
import {
  coverScope,
  matchupLeagues,
  timelineScopeParam,
} from '@/lib/model/scope'
import {
  followsFromParam,
  followsGame,
  followsToParam,
  matchesFilter,
} from '@/lib/model/timeline'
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

// ─── The browser's narrowing, as it was (src/components/timeline/
// timelineScope.ts and useTimelineScope.ts before docs/adr/0013's
// "Narrowing on the server"), kept verbatim to hold the server to it.
function predictionFollows(p: PredictionView): Array<Follow> {
  const out = new Map<string, Follow>()
  for (const leg of p.legs) {
    if (leg.playerId)
      out.set(`p:${leg.playerId}`, { kind: 'player', playerId: leg.playerId })
    else if (leg.game)
      out.set(`g:${leg.game.id}`, { kind: 'game', gameId: leg.game.id })
  }
  return [...out.values()]
}
function matchupFollows(league: FantasyLeagueView): Array<Follow> {
  const m = league.matchup
  const ids = [...(m?.mine.lineup ?? []), ...(m?.opponent?.lineup ?? [])]
    .filter((p) => p.starter && p.playerId)
    .map((p) => p.playerId!)
  return (ids.length ? [...new Set(ids)] : ['pl_none']).map((playerId) => ({
    kind: 'player' as const,
    playerId,
  }))
}
/**
 * What the browser read for a Scope: a selected Prediction (any of the
 * Viewer's) or Matchup (an enabled league's, with one) by its own Follows
 * once the Scope is set up; otherwise the Scope itself (coverScope). One
 * it doesn't have covers nothing (the browser showed the whole Scope
 * until its lists loaded; the server knows at once).
 */
function oldBrowserCover(
  scope: TimelineScope,
  basis: Parameters<typeof coverScope>[1],
  lists: {
    predictions: Array<PredictionView>
    fantasyLeagues: Array<FantasyLeagueView>
  },
): { follows: ReadonlyArray<Follow>; setup: string | null } {
  const [kind, id] = scope.split(/:(.*)/s)
  if (kind !== 'prediction' && kind !== 'matchup')
    return coverScope(scope, basis)
  const setup =
    kind === 'prediction'
      ? basis.kalshiLinked
        ? null
        : 'predictions'
      : basis.fantasyLinked
        ? null
        : 'fantasy'
  if (setup) return { follows: [], setup }
  if (kind === 'prediction') {
    const p = lists.predictions.find((x) => x.id === id)
    return { follows: p ? predictionFollows(p) : [], setup: null }
  }
  const l = matchupLeagues(lists.fantasyLeagues).find((x) => x.id === id)
  return { follows: l ? matchupFollows(l) : [], setup: null }
}

// ─── The browser's Stakes, as they were (src/lib/timeline/stakes.ts with
// TimelineScreen's inputs, before "Stakes on the server"), verbatim.
type OldSide = 'mine' | 'opponent'
interface OldLegStake {
  prediction: Pick<PredictionView, 'id' | 'title' | 'kind'>
  leg: Pick<
    PredictionView['legs'][number],
    'title' | 'playerName' | 'progress' | 'status'
  >
}
interface OldIndex {
  starters: Map<string, OldSide>
  starterTeams: Set<string>
  legs: Map<string, Array<OldLegStake>>
  predictionGames: Set<string>
}
function oldStakeIndex(
  leagues: ReadonlyArray<FantasyLeagueView>,
  predictions: ReadonlyArray<PredictionView>,
): OldIndex {
  const starters = new Map<string, OldSide>()
  const starterTeams = new Set<string>()
  for (const l of leagues) {
    if (!l.enabled || !l.matchup) continue
    const sides: Array<
      [
        OldSide,
        ReadonlyArray<{
          starter: boolean
          playerId?: string | null
          teamId?: string | null
        }>,
      ]
    > = [
      ['opponent', l.matchup.opponent?.lineup ?? []],
      ['mine', l.matchup.mine.lineup],
    ]
    for (const [side, lineup] of sides)
      for (const p of lineup) {
        if (!p.starter) continue
        if (p.playerId) starters.set(p.playerId, side)
        if (p.teamId) starterTeams.add(p.teamId)
      }
  }
  const legs = new Map<string, Array<OldLegStake>>()
  const predictionGames = new Set<string>()
  for (const p of predictions) {
    if (p.status !== 'open') continue
    for (const leg of p.legs) {
      if (leg.game) predictionGames.add(leg.game.id)
      if (!leg.playerId || leg.status !== 'pending') continue
      const list = legs.get(leg.playerId) ?? []
      list.push({
        prediction: { id: p.id, title: p.title, kind: p.kind },
        leg: {
          title: leg.title,
          playerName: leg.playerName,
          progress: leg.progress,
          status: leg.status,
        },
      })
      legs.set(leg.playerId, list)
    }
  }
  return { starters, starterTeams, legs, predictionGames }
}
const oldSurname = (name: string) => name.split(' ').slice(1).join(' ') || name
function oldItemStakes(item: TimelineItem, index: OldIndex) {
  if (item.kind === 'milestone') return { fantasy: null, legs: [] }
  const hits: Array<{ side: OldSide; name: string }> = []
  const legs: Array<OldLegStake> = []
  for (const p of item.players) {
    const side = index.starters.get(p.id)
    if (side) hits.push({ side, name: oldSurname(p.name) })
    legs.push(...(index.legs.get(p.id) ?? []))
  }
  const side = hits.some((h) => h.side === 'mine') ? 'mine' : 'opponent'
  const names = hits.filter((h) => h.side === side).map((h) => h.name)
  return {
    fantasy: names.length ? { side, names: [...new Set(names)] } : null,
    legs,
  }
}
function oldAffectsViewer(item: TimelineItem, index: OldIndex): boolean {
  const s = oldItemStakes(item, index)
  return s.fantasy?.side === 'mine' || s.legs.length > 0
}
function oldGameStakes(
  game: GameSummary,
  index: OldIndex,
  follows: (g: GameSummary) => boolean,
) {
  const out: Array<string> = []
  if (follows(game)) out.push('following')
  if (index.predictionGames.has(game.id)) out.push('prediction')
  if (
    index.starterTeams.has(game.awayTeam.id) ||
    index.starterTeams.has(game.homeTeam.id)
  )
    out.push('fantasy')
  return out
}

const bearer = (t = token) => ({ authorization: `Bearer ${t}` })
const sorted = (follows: ReadonlyArray<Follow>) =>
  followsToParam(follows).split(',').sort().join(',')

describe.skipIf(!isBun)('Scopes on the server', () => {
  let serveApiV1: typeof ServeApiV1
  let rawSqlite: { prepare: (sql: string) => unknown }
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
    rawSqlite = sqlite as never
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
        prediction('u1~pr_open', 'open', `${DAY}T12:00:00Z`),
        prediction('u1~pr_open2', 'open', `${DAY}T13:00:00Z`),
        prediction('u1~pr_settled', 'settled', `${DAY}T11:00:00Z`),
      ])
    const leg = (
      predictionId: string,
      position: number,
      gameId: string | null,
      playerId: string | null = null,
    ) => ({
      predictionId,
      position,
      marketTicker: `KX-${predictionId}-${position}`,
      eventTicker: `KX-${predictionId}`,
      side: 'yes',
      title: playerId ? `${playerId} 100+ yds` : 'leg',
      gameId,
      playerId,
    })
    await d
      .insert(schema.predictionLegs)
      .values([
        leg('u1~pr_open', 0, 'gm_cfb2'),
        leg('u1~pr_open', 1, 'gm_nfl'),
        leg('u1~pr_open', 2, null),
        leg('u1~pr_open2', 0, 'gm_nfl'),
        leg('u1~pr_open2', 1, 'gm_nfl', 'pl_a'),
        leg('u1~pr_settled', 0, 'gm_nba', 'pl_b'),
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
        id: 'u1~fl_1',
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
    // The plays' Players, and the Matchup's Lineups, as their syncs index
    // them (coverage reads these).
    run(
      "INSERT INTO item_players (item_id, player_id) VALUES ('it_nfl_td','pl_a'),('it_nba','pl_b')",
    )
    run(`INSERT INTO fantasy_players (league_row_id, espn_id, side, player_id, starter) VALUES
      ('u1~fl_1',1,'mine','pl_a',1),('u1~fl_1',2,'mine','pl_bench',0),('u1~fl_1',3,'opponent','pl_b',1)`)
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
    'prediction:u1~pr_open',
    'prediction:u1~pr_open2',
    'prediction:u1~pr_settled',
    'prediction:u1~pr_none',
    'matchup:u1~fl_1',
    'matchup:u1~fl_none',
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
      const predictions = await readPredictions(ctx)
      const fantasyLeagues = await fantasy.readFantasyLeagues(ctx)
      for (const scope of SCOPES) {
        const server = await resolveScope(ctx, scope)
        const browser = oldBrowserCover(scope, basis, {
          predictions,
          fantasyLeagues,
        })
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

  it('pages a Scope’s Timeline: exactly the day’s items its Follows cover', async () => {
    const { readItems } = await import('@/lib/timeline/read')
    const day = await readItems(state.db as never, [
      'it_nfl_run',
      'it_nfl_td',
      'it_cfb_td',
      'it_cfb2_td',
      'it_nba',
    ])
    for (const scope of [
      'following',
      'all',
      'predictions',
      'fantasy',
      'league:cfb',
      'prediction:u1~pr_open',
      'prediction:u1~pr_open2',
      'matchup:u1~fl_1',
    ]) {
      const byScope = await api(
        `/api/v1/timeline?sportsDay=${DAY}&scope=${encodeURIComponent(scope)}&includeRoutine=true`,
      )
      expect(byScope.status, scope).toBe(200)
      const page = timelinePageSchema.parse(byScope.body)
      expect(page.scope).toBe(scope)
      expect(page.setup).toBeNull()
      const filter = {
        follows: followsFromParam(page.follows),
        includeRoutine: true,
      }
      expect(page.items.map((i) => i.id).sort(), scope).toEqual(
        day
          .filter((i) => matchesFilter(i, filter))
          .map((i) => i.id)
          .sort(),
      )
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

  it('refuses follows= (retired for scope=), and wants a scope', async () => {
    for (const path of [
      `/api/v1/timeline?sportsDay=${DAY}&follows=league:nfl`,
      `/api/v1/timeline?sportsDay=${DAY}&scope=all&follows=league:nfl`,
      `/api/v1/timeline/changes?since=0&follows=league:nfl`,
    ]) {
      const res = await api(path)
      expect(res.status, path).toBe(400)
      expect(apiErrorSchema.parse(res.body).error.message).toMatch(
        /follows= is no longer taken/,
      )
    }
    for (const query of [
      '',
      '&scope=nfl',
      '&scope=league:xfl',
      '&scope=prediction:',
      '&scope=matchup:a%20b',
    ]) {
      const res = await api(`/api/v1/timeline?sportsDay=${DAY}${query}`)
      expect(res.status, query).toBe(400)
      expect(apiErrorSchema.parse(res.body).error.code).toBe('bad_request')
    }
  })

  it('narrows to one Prediction or Matchup, as the browser did', async () => {
    const page = async (scope: string, t = token) =>
      timelinePageSchema.parse(
        (
          await api(
            `/api/v1/timeline?sportsDay=${DAY}&scope=${scope}&includeRoutine=1`,
            t,
          )
        ).body,
      )
    // A Player Leg covers that Player's plays, the other Legs their Games.
    const combo = await page('prediction:u1~pr_open2')
    expect(sorted(followsFromParam(combo.follows))).toBe(
      'game:gm_nfl,player:pl_a',
    )
    expect(combo.items.map((i) => i.id)).toEqual(['it_nfl_td', 'it_nfl_run'])
    // Settled ones narrow too (the Predictions screen lists them).
    expect((await page('prediction:u1~pr_settled')).follows).toBe('player:pl_b')
    // Either side's Starters, not the bench.
    const matchup = await page('matchup:u1~fl_1')
    expect(sorted(followsFromParam(matchup.follows))).toBe(
      'player:pl_a,player:pl_b',
    )
    expect(matchup.items.map((i) => i.id)).toEqual(['it_nba', 'it_nfl_td'])
    // One the Viewer doesn't have (or another Viewer's) covers nothing.
    expect(await page('prediction:u1~pr_none')).toMatchObject({
      items: [],
      follows: '',
      setup: null,
    })
    // Not linked: what the Scope needs first.
    expect(await page('prediction:u1~pr_open', otherToken)).toMatchObject({
      items: [],
      setup: 'predictions',
    })
    expect(await page('matchup:u1~fl_1', otherToken)).toMatchObject({
      items: [],
      setup: 'fantasy',
    })
  })

  it('tags items and Games with Stakes, as the browser did from its own reads', async () => {
    const ctx = {
      db: state.db as never,
      env,
      viewer: { id: 'u1', name: 'V', email: 'v@example.com', image: null },
    }
    const { readPredictions } = await import('@/lib/kalshi/read')
    const { readFantasyLeagues } = await import('@/lib/fantasy/read')
    const { readViewerState } = await import('@/lib/viewer/read')
    // TimelineScreen's inputs: enabled Matchups, open Predictions, /me.
    const leagues = matchupLeagues(await readFantasyLeagues(ctx))
    const open = (await readPredictions(ctx)).filter((p) => p.status === 'open')
    const index = oldStakeIndex(leagues, open)
    const viewerFollows = (await readViewerState(ctx)).follows.map(
      (f) => f.follow,
    )
    for (const scope of ['all', 'fantasy', 'prediction:u1~pr_open2']) {
      const page = timelinePageSchema.parse(
        (
          await api(
            `/api/v1/timeline?sportsDay=${DAY}&scope=${scope}&includeRoutine=1`,
          )
        ).body,
      )
      expect(page.hasStakes).toBe(
        index.starters.size > 0 || index.legs.size > 0,
      )
      for (const item of page.items) {
        const old = oldItemStakes(item, index)
        const nothing = !old.fantasy && old.legs.length === 0
        expect(item.stakes, item.id).toEqual(
          nothing ? null : { ...old, affectsMe: oldAffectsViewer(item, index) },
        )
      }
    }
    // pl_a: the Viewer's own Starter, and a pending Leg.
    const fantasy = timelinePageSchema.parse(
      (await api(`/api/v1/timeline?sportsDay=${DAY}&scope=fantasy`)).body,
    )
    expect(fantasy.items.find((i) => i.id === 'it_nfl_td')?.stakes).toEqual({
      affectsMe: true,
      fantasy: { side: 'mine', names: ['A'] },
      legs: [
        {
          prediction: {
            id: 'u1~pr_open2',
            title: 'u1~pr_open2',
            kind: 'combo',
          },
          leg: {
            title: 'pl_a 100+ yds',
            playerName: null,
            progress: null,
            status: 'pending',
          },
        },
      ],
    })
    // pl_b: the opponent's, and only a settled Prediction's Leg.
    expect(fantasy.items.find((i) => i.id === 'it_nba')?.stakes).toEqual({
      affectsMe: false,
      fantasy: { side: 'opponent', names: ['B'] },
      legs: [],
    })

    const games = gamesSchema.parse(
      (await api(`/api/v1/games?sportsDay=${DAY}`)).body,
    )
    expect(games.length).toBeGreaterThan(0)
    for (const g of games)
      expect(g.stakes, g.id).toEqual(
        oldGameStakes(g, index, (x) => followsGame(x, viewerFollows)),
      )
    expect(games.find((g) => g.id === 'gm_nfl')?.stakes).toEqual([
      'following',
      'prediction',
    ])

    // Nothing linked: no Stakes, every item null, Games only Following.
    const theirs = timelinePageSchema.parse(
      (
        await api(
          `/api/v1/timeline?sportsDay=${DAY}&scope=all&includeRoutine=1`,
          otherToken,
        )
      ).body,
    )
    expect(theirs.hasStakes).toBe(false)
    expect(theirs.items.every((i) => i.stakes === null)).toBe(true)
  })

  it('tags /live upserts by id on /timeline/stakes', async () => {
    const res = await api(
      '/api/v1/timeline/stakes?items=it_nfl_td,it_nfl_run,it_missing',
    )
    expect(res.status).toBe(200)
    const answer = timelineStakesSchema.parse(res.body)
    expect(answer.hasStakes).toBe(true)
    expect(
      answer.items.map((i) => [i.id, i.stakes?.affectsMe ?? null]),
    ).toEqual(
      expect.arrayContaining([
        ['it_nfl_td', true],
        ['it_nfl_run', null],
      ]),
    )
    expect(answer.items).toHaveLength(2)
    const many = Array.from({ length: 101 }, (_, i) => `it_${i}`).join(',')
    for (const query of ['', '?items=', `?items=${many}`])
      expect((await api(`/api/v1/timeline/stakes${query}`)).status, query).toBe(
        400,
      )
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
      device: { name: 'Mac', scopes: ['read', 'account'] },
    })
    expect(viewer).not.toHaveProperty('firstRunDone')
    expect(viewer).not.toHaveProperty('isAdmin')
  })

  it('serves /me (deprecated) until its Sunset, and says so', async () => {
    const res = await serveApiV1(
      new Request(`${BASE}/api/v1/me`, { headers: bearer() }),
      env,
    )
    expect(res.status).toBe(200)
    expect(res.headers.get('deprecation')).toMatch(/^@\d+$/)
    expect(new Date(res.headers.get('sunset')!).toISOString()).toBe(
      '2027-02-01T00:00:00.000Z',
    )
    expect(res.headers.get('link')).toBe(
      '</api/v1/viewer>; rel="successor-version"',
    )
    const viewer = await serveApiV1(
      new Request(`${BASE}/api/v1/viewer`, { headers: bearer() }),
      env,
    )
    expect(viewer.headers.get('deprecation')).toBeNull()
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
    // As this Viewer sees them: with their Stakes.
    const upsert = answer.changes.find((c) => c.type === 'upsert')
    expect(upsert?.type === 'upsert' && upsert.item.stakes?.affectsMe).toBe(
      true,
    )
    const game = answer.changes.find((c) => c.type === 'game')
    expect(game?.type === 'game' && game.game.stakes).toEqual([
      'following',
      'prediction',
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
      '?since=0&scope=prediction:',
    ]) {
      expect(
        (await api(`/api/v1/timeline/changes${query}`)).status,
        query,
      ).toBe(400)
    }
  })

  // ─── One Timeline read, its Scope and Stakes sharing the Viewer's
  // connection and league reads (src/lib/timeline/viewerReads.ts).
  const SHARED_TABLES = [
    'kalshi_accounts',
    'espn_accounts',
    'sleeper_accounts',
    'fantasy_leagues',
  ] as const
  /** Statements from each shared table while `read` runs. */
  async function sharedReads(
    read: () => Promise<unknown>,
    fail?: (sql: string) => boolean,
  ) {
    const counts = Object.fromEntries(SHARED_TABLES.map((t) => [t, 0]))
    const prepare = rawSqlite.prepare.bind(rawSqlite)
    const spy = vi.spyOn(rawSqlite, 'prepare').mockImplementation(((
      sql: string,
    ) => {
      for (const t of SHARED_TABLES)
        if (new RegExp(`from "${t}"`, 'i').test(sql)) counts[t]++
      if (fail?.(sql)) throw new Error('D1 is down')
      return prepare(sql)
    }) as never)
    try {
      await read()
    } finally {
      spy.mockRestore()
    }
    return counts
  }
  const ctxOf = (id: string) => ({
    db: state.db as never,
    viewer: { id, name: 'V', email: 'v@example.com', image: null },
  })
  const readPage = async (id: string, scope: string) => {
    const { readTimeline } = await import('@/lib/timeline/read')
    return readTimeline(ctxOf(id), {
      sportsDay: DAY,
      scope,
      includeRoutine: true,
    })
  }

  // Counts statements: sealing each test's rows first is many.
  it.skipIf(process.env.SEALED_ROWS).each([
    // Linked Fantasy (ESPN) and Kalshi: each connection and the leagues
    // once, not twice (6 → 3 for the Fantasy helpers, Kalshi 1).
    ['u1', 'fantasy', { kalshi: 1, espn: 1, sleeper: 1, leagues: 1 }],
    ['u1', 'matchup:u1~fl_1', { kalshi: 1, espn: 1, sleeper: 1, leagues: 1 }],
    // Nothing linked: both connections once (5 → 3); the Scope still
    // reads the leagues, the Stakes don't.
    ['u2', 'fantasy', { kalshi: 1, espn: 1, sleeper: 1, leagues: 1 }],
    ['u2', 'matchup:u1~fl_1', { kalshi: 1, espn: 1, sleeper: 1, leagues: 1 }],
    // Predictions: Kalshi once (2 → 1).
    ['u1', 'predictions', { kalshi: 1, espn: 1, sleeper: 1, leagues: 1 }],
    [
      'u1',
      'prediction:u1~pr_open',
      { kalshi: 1, espn: 1, sleeper: 1, leagues: 1 },
    ],
    ['u2', 'predictions', { kalshi: 1, espn: 1, sleeper: 1, leagues: 0 }],
    // Scopes that read none of these themselves: only the Stakes' reads.
    ['u1', 'following', { kalshi: 1, espn: 1, sleeper: 1, leagues: 1 }],
    ['u1', 'all', { kalshi: 1, espn: 1, sleeper: 1, leagues: 1 }],
    ['u1', 'league:nfl', { kalshi: 1, espn: 1, sleeper: 1, leagues: 1 }],
    ['u2', 'all', { kalshi: 1, espn: 1, sleeper: 1, leagues: 0 }],
  ] as const)(
    'reads %s’s connections and leagues once for a %s page',
    async (id, scope, want) => {
      expect(await sharedReads(() => readPage(id, scope))).toEqual({
        kalshi_accounts: want.kalshi,
        espn_accounts: want.espn,
        sleeper_accounts: want.sleeper,
        fantasy_leagues: want.leagues,
      })
    },
  )

  it.each(['u1', 'u2'])(
    'pages every Scope as its own Scope and Stakes reads say (%s)',
    async (id) => {
      const { resolveScope } = await import('@/lib/timeline/scopes')
      const { readStakeIndex, withItemStakes } =
        await import('@/lib/timeline/stakesRead')
      const { hasStakes } = await import('@/lib/timeline/stakes')
      const ctx = ctxOf(id)
      for (const scope of SCOPES) {
        const page = await readPage(id, timelineScopeParam(scope))
        // Each read on its own, nothing shared.
        const own = await resolveScope(ctx, scope)
        const index = await readStakeIndex(ctx)
        expect(page.setup, scope).toBe(own.setup)
        expect(page.follows, scope).toBe(followsToParam(own.follows))
        expect(page.hasStakes, scope).toBe(hasStakes(index))
        expect(page.items, scope).toEqual(
          withItemStakes(
            page.items.map(({ stakes: _stakes, ...item }) => item),
            index,
          ),
        )
      }
    },
  )

  it('keeps simultaneous Viewers’ reads apart', async () => {
    const scopes = ['fantasy', 'predictions', 'matchup:u1~fl_1', 'all']
    const alone = []
    for (const scope of scopes)
      for (const id of ['u1', 'u2']) alone.push(await readPage(id, scope))
    const together = await Promise.all(
      scopes.flatMap((scope) => ['u1', 'u2'].map((id) => readPage(id, scope))),
    )
    expect(together).toEqual(alone)
  })

  it('fails a read whose connection read fails, and reads afresh after', async () => {
    const before = await readPage('u1', 'fantasy')
    let failures = 0
    await expect(
      sharedReads(
        () => readPage('u1', 'fantasy'),
        (sql) => /from "espn_accounts"/i.test(sql) && failures++ === 0,
      ),
    ).rejects.toThrow('D1 is down')
    // Both sides shared the one failed read: it was asked for once.
    expect(failures).toBe(1)
    expect(await readPage('u1', 'fantasy')).toEqual(before)
  })
})
