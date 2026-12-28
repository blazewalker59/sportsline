/**
 * A Timeline's Scope (CONTEXT.md): All, Following, Predictions, Fantasy or
 * one League, and the main navigation's three tabs over them.
 */

import { DEFAULT_FOLLOWS } from './timeline'
import { isRowItem, visibleLeagues } from './leagues'
import { isCollege } from './types'
import type { scopeSetupSchema } from '@/lib/api/schemas'
import type { z } from 'zod'
import type { Follow, ViewerFollow } from './timeline'
import type { LeagueSettings, RowItem } from './leagues'
import type { League } from './types'

/**
 * Predictions: the Games the Viewer's open Predictions depend on. Fantasy:
 * plays by both sides' Starters in the Viewer's Matchups.
 */
export type Scope = 'all' | 'following' | 'predictions' | 'fantasy' | RowItem

export function parseScope(value: unknown): Scope | undefined {
  if (
    value === 'all' ||
    value === 'following' ||
    value === 'predictions' ||
    value === 'fantasy'
  )
    return value
  return isRowItem(value) ? value : undefined
}

/** The Scope the native apps' `default` names: their Follows if they have any. */
export function defaultScope(viewerFollows: ReadonlyArray<Follow>): Scope {
  return viewerFollows.length > 0 ? 'following' : 'all'
}

/**
 * A college Game or Team the Viewer opted into (CONTEXT.md, "Opt-in"): an
 * open Prediction's Game, or a followed Team. College Leagues are covered
 * by these, never as a whole.
 */
export interface OptIn {
  league: League
  follow: Extract<Follow, { kind: 'game' } | { kind: 'team' }>
}

/** A League as Follows: the whole of it, or for college what's opted in. */
function leagueFollows(
  league: League,
  optIns: ReadonlyArray<OptIn>,
): Array<Follow> {
  return isCollege(league)
    ? optIns.filter((o) => o.league === league).map((o) => o.follow)
    : [{ kind: 'league', league }]
}

/** The Follows a Scope's Timeline is fetched with. */
export function scopeFollows(
  scope: Scope,
  viewerFollows: ReadonlyArray<Follow>,
  /** The Viewer's visible Leagues: All leaves hidden ones out. */
  leagues?: ReadonlyArray<League>,
  /** The Games the Viewer's open Predictions depend on. */
  predictionGames: ReadonlyArray<string> = [],
  /** The Players starting in the Viewer's Fantasy Matchups, either side. */
  fantasyPlayers: ReadonlyArray<string> = [],
  /** The college Games and Teams the Viewer opted into. */
  optIns: ReadonlyArray<OptIn> = [],
): ReadonlyArray<Follow> {
  const all = leagues
    ? leagues.flatMap((league) => leagueFollows(league, optIns))
    : optIns.length > 0
      ? [...DEFAULT_FOLLOWS, ...optIns.map((o) => o.follow)]
      : DEFAULT_FOLLOWS
  switch (scope) {
    case 'all':
      return all
    case 'following':
      return viewerFollows.length > 0 ? viewerFollows : all
    case 'predictions':
      return predictionGames.map((gameId) => ({ kind: 'game', gameId }))
    case 'fantasy':
      return [{ kind: 'fantasy', playerIds: [...fantasyPlayers] }]
    default:
      return leagueFollows(scope, optIns)
  }
}

// ─── What a Scope covers, from what the Viewer has ─────────────────────────
// One rule for the web (useTimelineScope, from what it has loaded) and the
// server (src/lib/timeline/scopes.ts, from D1): the same inputs give the
// same Follows (docs/adr/0013, "Scopes on the server").

/**
 * What a Scope still needs before it has anything to show: Follows, a
 * Kalshi connection, a Fantasy connection, or (connected) a Matchup.
 */
export type ScopeSetup = z.output<typeof scopeSetupSchema>

/** An open Prediction, as far as its Scope cares: its Legs' Games. */
export interface PredictionGames {
  legs: ReadonlyArray<{ game: { id: string; league: League } | null }>
}

/** A Fantasy league, as far as its Scope cares: its Matchup's Lineups. */
export interface FantasyStarters {
  enabled: boolean
  matchup: {
    mine: { lineup: ReadonlyArray<Starter> }
    opponent: { lineup: ReadonlyArray<Starter> } | null
  } | null
}
interface Starter {
  starter: boolean
  playerId?: string | null
}

/** A Prediction, as narrowing to it cares: its Legs' Players and Games. */
export interface PredictionLegs {
  legs: ReadonlyArray<{
    playerId?: string | null
    game: { id: string } | null
  }>
}

/**
 * What one Prediction covers: plays naming each Player a Leg is about, and
 * the whole Game for every other Leg.
 */
export function predictionCover(p: PredictionLegs): Array<Follow> {
  const out = new Map<string, Follow>()
  for (const leg of p.legs) {
    if (leg.playerId)
      out.set(`p:${leg.playerId}`, { kind: 'player', playerId: leg.playerId })
    else if (leg.game)
      out.set(`g:${leg.game.id}`, { kind: 'game', gameId: leg.game.id })
  }
  return [...out.values()]
}

/**
 * What one Fantasy Matchup covers: plays naming either side's Starters.
 * (Unmatched Starters, team defenses among them, can't be followed by play.)
 */
export function matchupCover(league: FantasyStarters): Array<Follow> {
  const m = league.matchup
  const ids = [...(m?.mine.lineup ?? []), ...(m?.opponent?.lineup ?? [])]
    .filter((p) => p.starter && p.playerId)
    .map((p) => p.playerId!)
  // As Player Follows (a few dozen ids at most); with no Starters matched
  // yet, an id that covers nothing rather than every league's.
  return (ids.length ? [...new Set(ids)] : ['pl_none']).map((playerId) => ({
    kind: 'player' as const,
    playerId,
  }))
}

/** The Games the Viewer's open Predictions depend on, each once. */
export function predictionGamesOf(
  open: ReadonlyArray<PredictionGames>,
): Array<string> {
  return [
    ...new Set(
      open.flatMap((p) => p.legs.flatMap((l) => (l.game ? [l.game.id] : []))),
    ),
  ]
}

/** The leagues a Fantasy Scope reads: on, and with a Matchup. */
export function matchupLeagues<T extends FantasyStarters>(
  leagues: ReadonlyArray<T>,
): Array<T> {
  return leagues.filter((l) => l.enabled && l.matchup)
}

/** The Players starting on either side of those Matchups, each once. */
export function fantasyStartersOf(
  leagues: ReadonlyArray<FantasyStarters>,
): Array<string> {
  return [
    ...new Set(
      matchupLeagues(leagues).flatMap((l) =>
        [...l.matchup!.mine.lineup, ...(l.matchup!.opponent?.lineup ?? [])]
          .filter((p) => p.starter && p.playerId)
          .map((p) => p.playerId!),
      ),
    ),
  ]
}

/**
 * The college Games and Teams the Viewer opted into (CONTEXT.md,
 * "Opt-in"): an open Prediction's Games, and their followed Teams.
 */
export function optInsOf(
  open: ReadonlyArray<PredictionGames>,
  followed: ReadonlyArray<{ follow: ViewerFollow; league: League }>,
): Array<OptIn> {
  const out = new Map<string, OptIn>()
  for (const p of open)
    for (const leg of p.legs)
      if (leg.game && isCollege(leg.game.league))
        out.set(leg.game.id, {
          league: leg.game.league,
          follow: { kind: 'game', gameId: leg.game.id },
        })
  for (const f of followed)
    if (f.follow.kind === 'team' && isCollege(f.league))
      out.set(f.follow.teamId, { league: f.league, follow: f.follow })
  return [...out.values()]
}

/** Everything a Scope's Follows are made from. */
export interface ScopeBasis {
  /** The Viewer's Follows, each with its League. */
  followed: ReadonlyArray<{ follow: ViewerFollow; league: League }>
  /** Their League row: All covers the visible Leagues. */
  leagues: LeagueSettings
  /** Their open Predictions. */
  openPredictions: ReadonlyArray<PredictionGames>
  /** Their Fantasy leagues. */
  fantasyLeagues: ReadonlyArray<FantasyStarters>
  kalshiLinked: boolean
  fantasyLinked: boolean
  /**
   * For `prediction:<id>`: that Prediction of the Viewer's (any status),
   * or null if they have none by that id.
   */
  prediction?: PredictionLegs | null
  /**
   * For `matchup:<leagueId>`: that league of the Viewer's, if it's on and
   * has a Matchup (else null: there's nothing to narrow to).
   */
  matchup?: FantasyStarters | null
}

/**
 * A Timeline's Scope as the API names it: a Scope, with a League as
 * `league:<league>`; one Game (`game:<gameId>`); or the Predictions or
 * Fantasy Scope narrowed to one Prediction (`prediction:<id>`) or one
 * league's Matchup (`matchup:<leagueId>`).
 */
export type TimelineScope =
  Scope | `game:${string}` | `prediction:${string}` | `matchup:${string}`

/** What one Prediction or Matchup a Scope is narrowed to, if it is. */
export function narrowedTo(
  scope: TimelineScope,
): { kind: 'prediction' | 'matchup'; id: string } | null {
  for (const kind of ['prediction', 'matchup'] as const)
    if (scope.startsWith(`${kind}:`))
      return { kind, id: scope.slice(kind.length + 1) }
  return null
}

/**
 * `all`, `following`, `predictions`, `fantasy`, `league:nfl`, `game:gm_…`,
 * `prediction:<id>`, `matchup:<leagueId>`. A Prediction's id holds its
 * market's ticker (`<viewer>~KX…`), so those two take any id without
 * spaces or commas.
 */
export function parseTimelineScope(value: unknown): TimelineScope | undefined {
  if (typeof value !== 'string') return undefined
  if (value.startsWith('league:')) {
    const league = value.slice('league:'.length)
    return isRowItem(league) ? league : undefined
  }
  if (/^game:gm_\w+$/.test(value)) return value as `game:${string}`
  if (/^(prediction|matchup):[^\s,]{1,200}$/.test(value))
    return value as `prediction:${string}` | `matchup:${string}`
  return value === 'all' ||
    value === 'following' ||
    value === 'predictions' ||
    value === 'fantasy'
    ? value
    : undefined
}

/** A Scope as the API's `scope=` parameter names it. */
export function timelineScopeParam(scope: TimelineScope): string {
  return isRowItem(scope) ? `league:${scope}` : scope
}

/**
 * What a Scope still needs before it has anything to show, when
 * everything about the Viewer is known (the web's hook also waits on what
 * is still loading).
 */
export function scopeSetup(
  scope: TimelineScope,
  basis: Pick<ScopeBasis, 'followed' | 'kalshiLinked' | 'fantasyLinked'> & {
    fantasyLeagues: ReadonlyArray<FantasyStarters>
  },
): ScopeSetup | null {
  // Narrowed to one Prediction or Matchup: its Scope's link first (a
  // Matchup's league needn't have its Matchup in yet).
  const narrowed = narrowedTo(scope)?.kind
  if (scope === 'following' && basis.followed.length === 0) return 'following'
  if (
    (scope === 'predictions' || narrowed === 'prediction') &&
    !basis.kalshiLinked
  )
    return 'predictions'
  if ((scope === 'fantasy' || narrowed === 'matchup') && !basis.fantasyLinked)
    return 'fantasy'
  if (scope === 'fantasy' && matchupLeagues(basis.fantasyLeagues).length === 0)
    return 'fantasy-matchups'
  return null
}

/**
 * What a Scope covers for this Viewer: its Follows, or what it still
 * needs (and no Follows) when there's nothing behind it yet.
 */
export function coverScope(
  scope: TimelineScope,
  basis: ScopeBasis,
): { follows: ReadonlyArray<Follow>; setup: ScopeSetup | null } {
  const setup = scopeSetup(scope, basis)
  if (setup) return { follows: [], setup }
  if (scope.startsWith('game:'))
    return {
      follows: [{ kind: 'game', gameId: scope.slice('game:'.length) }],
      setup: null,
    }
  // One Prediction or Matchup; one the Viewer doesn't have covers nothing.
  const narrowed = narrowedTo(scope)
  if (narrowed?.kind === 'prediction')
    return {
      follows: basis.prediction ? predictionCover(basis.prediction) : [],
      setup: null,
    }
  if (narrowed?.kind === 'matchup')
    return {
      follows: basis.matchup ? matchupCover(basis.matchup) : [],
      setup: null,
    }
  return {
    follows: scopeFollows(
      scope as Scope,
      basis.followed.map((f) => f.follow),
      visibleLeagues(basis.leagues),
      predictionGamesOf(basis.openPredictions),
      fantasyStartersOf(basis.fantasyLeagues),
      optInsOf(basis.openPredictions, basis.followed),
    ),
    setup: null,
  }
}

/**
 * What a Scope's Follows depend on, as a string: the web's cache key for a
 * Scope's Timeline, so a page is read again when (only when) something
 * behind it changes. The inputs coverScope reads for that Scope, not the
 * Follows it makes from them.
 */
export function scopeBasisKey(
  scope: Scope,
  inputs: {
    viewerFollows: ReadonlyArray<Follow>
    leagues: ReadonlyArray<League>
    predictionGames: ReadonlyArray<string>
    fantasyPlayers: ReadonlyArray<string>
    optIns: ReadonlyArray<OptIn>
  },
): string {
  const optIns = inputs.optIns.map((o) => [o.league, o.follow])
  switch (scope) {
    case 'all':
      return JSON.stringify([inputs.leagues, optIns])
    case 'following':
      return JSON.stringify(
        inputs.viewerFollows.length > 0
          ? [inputs.viewerFollows]
          : [inputs.leagues, optIns],
      )
    case 'predictions':
      return JSON.stringify(inputs.predictionGames)
    case 'fantasy':
      return JSON.stringify(inputs.fantasyPlayers)
    default:
      return isCollege(scope)
        ? JSON.stringify(optIns.filter(([league]) => league === scope))
        : ''
  }
}

/**
 * The three tabs of the main navigation, each a way into the Timeline
 * (CONTEXT.md, "Scope"), in the order the nav shows them. Games (`all`)
 * stands for every Scope that filters it: All, Following, or one League.
 */
export type ScopeTab = 'all' | 'predictions' | 'fantasy'

/** What the Games tab can show. */
export type GamesFilter = 'all' | 'following' | RowItem

export const SCOPE_TABS: ReadonlyArray<ScopeTab> = [
  'all',
  'predictions',
  'fantasy',
]

/** Each tab's label, as the nav shows it. */
export const SCOPE_TAB_LABELS: Record<ScopeTab, string> = {
  all: 'Games',
  predictions: 'Predictions',
  fantasy: 'Fantasy',
}

/** The tab a Scope sits under: Games for Following and any League. */
export function scopeTab(scope: Scope): ScopeTab {
  return scope === 'predictions' || scope === 'fantasy' ? scope : 'all'
}

/**
 * The Scope the Timeline shows: narrowing to one Prediction or Matchup
 * implies its Scope; otherwise the one asked for (the link, or a tab),
 * else the one last chosen on this device, else All. A Scope with nothing
 * behind it yet (no Kalshi, no Fantasy) is still that Scope: the Timeline
 * offers to set it up rather than quietly showing another. But Following
 * is only a filter on Games: remembered with nobody left in it, it's All.
 */
export function chooseScope({
  requested,
  stored,
  viewerFollows,
  predictionId,
  matchupId,
}: {
  requested?: Scope
  stored?: Scope
  viewerFollows: ReadonlyArray<Follow>
  predictionId?: string | null
  matchupId?: string | null
}): Scope {
  if (predictionId) return 'predictions'
  if (matchupId) return 'fantasy'
  if (requested) return requested
  if (stored === 'following' && viewerFollows.length === 0) return 'all'
  return stored ?? 'all'
}

/**
 * The Scopes a swipe steps through, in the nav's order: Games (by the
 * filter last chosen there), Predictions, Fantasy. Always all three, so
 * the order never reshuffles.
 */
export function scopeStops(gamesFilter: GamesFilter): Array<Scope> {
  return SCOPE_TABS.map((tab) => (tab === 'all' ? gamesFilter : tab))
}

/**
 * The Scope a step moves to from `scope` (1: the next tab, -1: the one
 * before), or null at either end: it doesn't wrap. Any filter
 * stands in the Games tab's place.
 */
export function neighborScope(
  stops: ReadonlyArray<Scope>,
  scope: Scope,
  step: 1 | -1,
): Scope | null {
  const at = stops.findIndex((s) => scopeTab(s) === scopeTab(scope))
  if (at === -1) return null
  return stops[at + step] ?? null
}
