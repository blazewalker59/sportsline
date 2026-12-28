/**
 * The Timeline's queries: a Sports Day's pages for one Scope (or one set
 * of Follows), and its Games. Each key comes with its fetch and timing, so
 * the Timeline, its route loader and the screens that borrow today's Games
 * share entries.
 */

import { infiniteQueryOptions, queryOptions } from '@tanstack/react-query'
import { getGames, getTimeline } from './server'
import type { QueryClient } from '@tanstack/react-query'
import type { TimelinePage } from './server'
import type { Scope, TimelineScope } from '@/lib/model/scope'
import type { ViewerState } from '@/lib/viewer/server'
import {
  chooseScope,
  optInsOf,
  scopeBasisKey,
  timelineScopeParam,
} from '@/lib/model/scope'
import { DEFAULT_LEAGUE_SETTINGS, visibleLeagues } from '@/lib/model/leagues'

const STALE_MS = 30_000

/**
 * What a Timeline reads: a Scope (or one Prediction or Matchup it's
 * narrowed to), turned into Follows on the server; `basis` is what those
 * Follows depend on, for the cache key.
 */
export interface TimelineSource {
  scope: TimelineScope
  basis: string
}

/** A source's place in the cache: its Scope, and what that depends on. */
export function timelineSourceKey(source: TimelineSource): string {
  return `scope:${source.scope}|${source.basis}`
}

export function timelineKey(sportsDay: string, sourceKey: string) {
  return ['timeline', sportsDay, sourceKey] as const
}

/** Every cached Scope's pages for one Sports Day. */
export function timelineDayKey(sportsDay: string) {
  return ['timeline', sportsDay] as const
}

export function gamesKey(sportsDay: string) {
  return ['games', sportsDay] as const
}

export function timelineQuery(sportsDay: string, source: TimelineSource) {
  return infiniteQueryOptions({
    queryKey: timelineKey(sportsDay, timelineSourceKey(source)),
    queryFn: ({ pageParam }) =>
      getTimeline({
        data: {
          sportsDay,
          scope: timelineScopeParam(source.scope),
          includeRoutine: true,
          ...(pageParam ? { before: pageParam } : {}),
        },
      }),
    initialPageParam: null as string | null,
    getNextPageParam: (last: TimelinePage) => last.nextBefore,
    staleTime: STALE_MS,
  })
}

export function gamesQuery(sportsDay: string) {
  return queryOptions({
    queryKey: gamesKey(sportsDay),
    queryFn: () => getGames({ data: { sportsDay } }),
    staleTime: STALE_MS,
  })
}

/**
 * What a Timeline opens with before anything only the device knows (its
 * remembered Scope) or anything still loading (Predictions, Fantasy) is
 * in: what the server renders and the first client render match. Null
 * when the Scope depends on those, or has nothing to show yet, so there's
 * nothing to prefetch.
 */
export function openingSource(
  state: ViewerState,
  requested: Scope | undefined,
  /** The one last chosen on this device. */
  stored?: Scope,
): TimelineSource | null {
  const viewerFollows = state.follows.map((f) => f.follow)
  const scope = chooseScope({ requested, stored, viewerFollows })
  if (scope === 'predictions' || scope === 'fantasy') return null
  return {
    scope,
    basis: scopeBasisKey(scope, {
      viewerFollows,
      leagues: visibleLeagues(state.leagues ?? DEFAULT_LEAGUE_SETTINGS),
      // Predictions and Fantasy are still loading in the first render.
      predictionGames: [],
      fantasyPlayers: [],
      optIns: optInsOf([], state.follows),
    }),
  }
}

/** Warm a Sports Day's opening Timeline and its Games. */
export function prefetchTimeline(
  queryClient: QueryClient,
  sportsDay: string,
  source: TimelineSource | null,
): Promise<unknown> {
  return Promise.all([
    source !== null &&
      queryClient.prefetchInfiniteQuery(timelineQuery(sportsDay, source)),
    queryClient.prefetchQuery(gamesQuery(sportsDay)),
  ])
}
