/**
 * Scopes on the server (docs/adr/0013): coverScope, which the server's
 * resolveScope runs, gives the Follows the web's Timeline used to build in
 * the browser, for every Scope and a spread of Viewers; and the web's
 * cache key for a Scope changes whenever those Follows would.
 */

import { describe, expect, it } from 'vitest'
import type {
  FantasyStarters,
  OptIn,
  PredictionGames,
  Scope,
  ScopeBasis,
} from '@/lib/model/scope'
import type { Follow, ViewerFollow } from '@/lib/model/timeline'
import type { League } from '@/lib/model/types'
import {
  coverScope,
  fantasyStartersOf,
  optInsOf,
  parseTimelineScope,
  predictionGamesOf,
  scopeBasisKey,
  scopeFollows,
  timelineScopeParam,
} from '@/lib/model/scope'
import {
  DEFAULT_LEAGUE_SETTINGS,
  ROW_ITEMS,
  visibleLeagues,
} from '@/lib/model/leagues'
import { followsToParam } from '@/lib/model/timeline'
import { isCollege } from '@/lib/model/types'

/**
 * The web's Timeline before Scopes moved to the server: useTimelineScope's
 * own derivation of predictionGames, fantasyPlayers, optIns and setup, as
 * it stood, feeding scopeFollows. Kept here verbatim as the reference.
 */
function browserFollows(scope: Scope, b: ScopeBasis) {
  const followed = b.followed
  const viewerFollows = followed.map((f) => f.follow)
  const openPredictions = b.openPredictions
  const predictionGames = [
    ...new Set(
      openPredictions.flatMap((p) =>
        p.legs.flatMap((l) => (l.game ? [l.game.id] : [])),
      ),
    ),
  ]
  const fantasyLeagues = b.fantasyLeagues.filter((l) => l.enabled && l.matchup)
  const fantasyPlayers = [
    ...new Set(
      fantasyLeagues.flatMap((l) =>
        [...l.matchup!.mine.lineup, ...(l.matchup!.opponent?.lineup ?? [])]
          .filter((p) => p.starter && p.playerId)
          .map((p) => p.playerId!),
      ),
    ),
  ]
  const setup =
    scope === 'following' && viewerFollows.length === 0
      ? 'following'
      : scope === 'predictions' && !b.kalshiLinked
        ? 'predictions'
        : scope === 'fantasy' && !b.fantasyLinked
          ? 'fantasy'
          : scope === 'fantasy' && fantasyLeagues.length === 0
            ? 'fantasy-matchups'
            : null
  const leagues = visibleLeagues(b.leagues)
  const out = new Map<string, OptIn>()
  for (const p of openPredictions)
    for (const leg of p.legs)
      if (leg.game && isCollege(leg.game.league))
        out.set(leg.game.id, {
          league: leg.game.league,
          follow: { kind: 'game', gameId: leg.game.id },
        })
  for (const f of followed)
    if (f.follow.kind === 'team' && isCollege(f.league))
      out.set(f.follow.teamId, { league: f.league, follow: f.follow })
  const optIns = [...out.values()]
  return {
    setup,
    follows: setup
      ? []
      : scopeFollows(
          scope,
          viewerFollows,
          leagues,
          predictionGames,
          fantasyPlayers,
          optIns,
        ),
  }
}

const team = (teamId: string, league: League) => ({
  follow: { kind: 'team', teamId } as ViewerFollow,
  league,
})
const prediction = (
  ...games: Array<[string, League] | null>
): PredictionGames => ({
  legs: games.map((g) => ({ game: g ? { id: g[0], league: g[1] } : null })),
})
const starter = (playerId: string | null, isStarter = true) => ({
  starter: isStarter,
  playerId,
})
const fantasyLeague = (
  enabled: boolean,
  mine: Array<ReturnType<typeof starter>> | null,
  opponent: Array<ReturnType<typeof starter>> | null = null,
): FantasyStarters => ({
  enabled,
  matchup: mine
    ? { mine: { lineup: mine }, opponent: opponent && { lineup: opponent } }
    : null,
})

const nobody: ScopeBasis = {
  followed: [],
  leagues: DEFAULT_LEAGUE_SETTINGS,
  openPredictions: [],
  fantasyLeagues: [],
  kalshiLinked: false,
  fantasyLinked: false,
}

/** A spread of Viewers: what each Scope's Follows are made from. */
const VIEWERS: Record<string, ScopeBasis> = {
  nobody,
  'follows a team': { ...nobody, followed: [team('tm_phi', 'mlb')] },
  'follows everything': {
    ...nobody,
    followed: [
      { follow: { kind: 'league', league: 'nba' }, league: 'nba' },
      team('tm_phi', 'mlb'),
      { follow: { kind: 'player', playerId: 'pl_x' }, league: 'nfl' },
      team('tm_bama', 'cfb'),
      team('tm_duke', 'cbb'),
    ],
  },
  'hides and reorders Leagues': {
    ...nobody,
    followed: [team('tm_uga', 'cfb')],
    leagues: { order: ['nhl', 'cfb', 'nfl', 'mlb', 'nba', 'cbb'], hidden: [] },
  },
  'hides college and the NBA': {
    ...nobody,
    followed: [team('tm_uga', 'cfb')],
    leagues: { ...DEFAULT_LEAGUE_SETTINGS, hidden: ['nba', 'cfb'] },
  },
  'has open Predictions': {
    ...nobody,
    kalshiLinked: true,
    openPredictions: [
      prediction(['gm_nfl1', 'nfl'], ['gm_cfb1', 'cfb'], null),
      prediction(['gm_nfl1', 'nfl'], ['gm_cbb1', 'cbb']),
    ],
  },
  'linked Kalshi, nothing open': { ...nobody, kalshiLinked: true },
  'plays Fantasy': {
    ...nobody,
    fantasyLinked: true,
    fantasyLeagues: [
      fantasyLeague(
        true,
        [starter('pl_a'), starter('pl_b', false), starter(null)],
        [starter('pl_c'), starter('pl_a')],
      ),
      fantasyLeague(false, [starter('pl_off')]),
      fantasyLeague(true, null),
    ],
  },
  'linked Fantasy, no Matchups': {
    ...nobody,
    fantasyLinked: true,
    fantasyLeagues: [fantasyLeague(true, null), fantasyLeague(false, [])],
  },
  'a bit of everything': {
    followed: [team('tm_phi', 'mlb'), team('tm_bama', 'cfb')],
    leagues: { ...DEFAULT_LEAGUE_SETTINGS, hidden: ['nhl'] },
    openPredictions: [prediction(['gm_cfb2', 'cfb'], ['gm_mlb1', 'mlb'])],
    fantasyLeagues: [fantasyLeague(true, [starter('pl_z')])],
    kalshiLinked: true,
    fantasyLinked: true,
  },
}

const SCOPES: Array<Scope> = [
  'all',
  'following',
  'predictions',
  'fantasy',
  ...ROW_ITEMS,
]

const param = (follows: ReadonlyArray<Follow>) => followsToParam(follows)

describe('coverScope (the server’s Scopes)', () => {
  for (const [viewer, basis] of Object.entries(VIEWERS)) {
    it.each(SCOPES)(`matches the browser's Follows: ${viewer}, %s`, (scope) => {
      const server = coverScope(scope, basis)
      const browser = browserFollows(scope, basis)
      expect(server.setup).toBe(browser.setup)
      expect(param(server.follows)).toBe(param(browser.follows))
    })
  }

  it('narrows to one Prediction: its Player Legs’ Players, the others’ Games', () => {
    const basis = {
      ...nobody,
      kalshiLinked: true,
      prediction: {
        legs: [
          { playerId: 'pl_a', game: { id: 'gm_1' } },
          { playerId: null, game: { id: 'gm_2' } },
          { playerId: 'pl_a', game: { id: 'gm_1' } },
          { playerId: null, game: null },
        ],
      },
    }
    expect(coverScope('prediction:p1', basis)).toEqual({
      follows: [
        { kind: 'player', playerId: 'pl_a' },
        { kind: 'game', gameId: 'gm_2' },
      ],
      setup: null,
    })
    expect(coverScope('prediction:p1', { ...basis, prediction: null })).toEqual(
      { follows: [], setup: null },
    )
    expect(
      coverScope('prediction:p1', { ...basis, kalshiLinked: false }),
    ).toEqual({ follows: [], setup: 'predictions' })
  })

  it('narrows to one Matchup: either side’s Starters', () => {
    const lineup = (ids: Array<[string | null, boolean]>) =>
      ids.map(([playerId, starts]) => ({ playerId, starter: starts }))
    const league: FantasyStarters = {
      enabled: true,
      matchup: {
        mine: {
          lineup: lineup([
            ['pl_a', true],
            ['pl_bench', false],
          ]),
        },
        opponent: {
          lineup: lineup([
            ['pl_b', true],
            [null, true],
            ['pl_a', true],
          ]),
        },
      },
    }
    const basis = { ...nobody, fantasyLinked: true, matchup: league }
    expect(param(coverScope('matchup:fl_1', basis).follows)).toBe(
      'player:pl_a,player:pl_b',
    )
    // No Starter matched yet: an id that covers nothing, not every play.
    const empty = {
      ...league,
      matchup: { mine: { lineup: [] }, opponent: null },
    }
    expect(
      coverScope('matchup:fl_1', { ...basis, matchup: empty }).follows,
    ).toEqual([{ kind: 'player', playerId: 'pl_none' }])
    expect(coverScope('matchup:fl_1', { ...basis, matchup: null })).toEqual({
      follows: [],
      setup: null,
    })
    // Its league needn't have its Matchup in for the Scope to be set up.
    expect(
      coverScope('matchup:fl_1', { ...basis, fantasyLinked: false }).setup,
    ).toBe('fantasy')
  })

  it('covers one Game as a Game Follow', () => {
    expect(coverScope('game:gm_1', nobody)).toEqual({
      follows: [{ kind: 'game', gameId: 'gm_1' }],
      setup: null,
    })
  })
})

describe('scopeBasisKey (the web’s cache key for a Scope)', () => {
  const inputs = (b: ScopeBasis) => ({
    viewerFollows: b.followed.map((f) => f.follow),
    leagues: visibleLeagues(b.leagues),
    predictionGames: predictionGamesOf(b.openPredictions),
    fantasyPlayers: fantasyStartersOf(b.fantasyLeagues),
    optIns: optInsOf(b.openPredictions, b.followed),
  })
  const viewers = Object.values(VIEWERS)

  it.each(SCOPES)('changes whenever %s’s Follows would', (scope) => {
    for (const a of viewers)
      for (const b of viewers) {
        const [ca, cb] = [coverScope(scope, a), coverScope(scope, b)]
        // A Scope still to set up isn't read by Scope at all.
        if (ca.setup || cb.setup) continue
        if (param(ca.follows) === param(cb.follows)) continue
        expect(scopeBasisKey(scope, inputs(a))).not.toBe(
          scopeBasisKey(scope, inputs(b)),
        )
      }
  })

  it('stays put for what a Scope doesn’t read', () => {
    const a = inputs(VIEWERS['follows a team'])
    const b = inputs(VIEWERS['plays Fantasy'])
    expect(scopeBasisKey('nfl', a)).toBe(scopeBasisKey('nfl', b))
    expect(scopeBasisKey('predictions', a)).toBe(
      scopeBasisKey('predictions', b),
    )
  })
})

describe('the API’s scope parameter', () => {
  it.each([
    ['all', 'all'],
    ['following', 'following'],
    ['predictions', 'predictions'],
    ['fantasy', 'fantasy'],
    ['league:nfl', 'nfl'],
    ['league:cfb', 'cfb'],
    ['game:gm_abc123', 'game:gm_abc123'],
    [
      'prediction:u1~KXNFLGAME-26OCT17KCBUF-KC',
      'prediction:u1~KXNFLGAME-26OCT17KCBUF-KC',
    ],
    ['matchup:fl_1', 'matchup:fl_1'],
  ])('reads %s', (value, scope) => {
    expect(parseTimelineScope(value)).toBe(scope)
    expect(timelineScopeParam(parseTimelineScope(value)!)).toBe(value)
  })

  it.each([
    'nfl',
    'league:xfl',
    'game:',
    'game:x y',
    'prediction:',
    'prediction:a,b',
    'matchup:a b',
    `matchup:${'x'.repeat(201)}`,
    'everything',
    '',
  ])('refuses %j', (value) => expect(parseTimelineScope(value)).toBeUndefined())
})
