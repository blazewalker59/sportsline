/**
 * The Timeline's Scope and what it reads: the Viewer's Follows, their open
 * Predictions and Fantasy Matchups (for the board's cards), the one
 * selected (if any), and the Scope the feed is read with, which the server
 * turns into Follows, setup and Stakes (docs/adr/0013). Selecting a
 * Prediction or Matchup is a navigation, so it lives in the URL like the
 * Scope.
 */

import { useNavigate } from '@tanstack/react-router'
import { useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useMemo, useRef } from 'react'
import { readStoredScope, storeScope } from './timelineScope'
import type { Scope, TimelineScope } from '@/lib/model/scope'
import type { TimelineSource } from '@/lib/timeline/queries'
import type { FantasyLeagueView } from '@/lib/fantasy/server'
import type { PredictionView } from '@/lib/kalshi/predictionViews'
import { useDeviceValue } from '@/lib/useDeviceValue'
import { useFantasy, useFantasyConnected } from '@/lib/fantasy/useFantasy'
import {
  useKalshiConnection,
  usePredictions,
} from '@/lib/kalshi/usePredictions'
import {
  chooseScope,
  fantasyStartersOf,
  matchupLeagues,
  optInsOf,
  predictionGamesOf,
  scopeBasisKey,
} from '@/lib/model/scope'
import {
  DEFAULT_LEAGUE_SETTINGS,
  visibleLeagues,
  visibleRowItems,
} from '@/lib/model/leagues'
import { useViewer } from '@/lib/viewer/useViewer'

/** Every Sports Day's Games (gamesKey's prefix). */
const GAMES_KEY = ['games'] as const

export type { ScopeSetup } from '@/lib/model/scope'

/**
 * What the Timeline's Stakes depend on, without the Legs' counts: whose
 * Starters, and the Legs on Players and Games.
 */
function stakesKey(
  leagues: ReadonlyArray<FantasyLeagueView>,
  open: ReadonlyArray<PredictionView>,
): string {
  const starters = leagues.flatMap((l) =>
    [
      ...(l.matchup?.mine.lineup ?? []).map((p) => ['mine', p] as const),
      ...(l.matchup?.opponent?.lineup ?? []).map(
        (p) => ['opponent', p] as const,
      ),
    ]
      .filter(([, p]) => p.starter)
      .map(([side, p]) => [side, p.playerId ?? null, p.teamId ?? null]),
  )
  const legs = open.flatMap((p) =>
    p.legs.map((l) => [
      p.id,
      l.playerId,
      l.game?.id ?? null,
      l.status,
      l.settled,
    ]),
  )
  return JSON.stringify([starters, legs])
}

/**
 * The server tags plays and Games with the Viewer's Stakes as it reads
 * them. When those change here (a Starter swapped in, a Prediction opened,
 * a Leg decided), the day's pages and Games are read again, so the tags
 * follow; a Leg's count moving alone doesn't.
 */
function useStakesRefresh(
  leagues: ReadonlyArray<FantasyLeagueView>,
  open: ReadonlyArray<PredictionView>,
  /** Both lists are in (until then there's nothing to compare). */
  ready: boolean,
): void {
  const queryClient = useQueryClient()
  const key = useMemo(
    () => (ready ? stakesKey(leagues, open) : null),
    [leagues, open, ready],
  )
  const last = useRef<string | null>(null)
  useEffect(() => {
    if (key === null) return
    const before = last.current
    last.current = key
    if (before === null || before === key) return
    void queryClient.invalidateQueries({ queryKey: ['timeline'] })
    void queryClient.invalidateQueries({ queryKey: GAMES_KEY })
  }, [key, queryClient])
}

export function useTimelineScope({
  requestedScope,
  predictionId,
  matchupId,
}: {
  requestedScope?: Scope
  predictionId: string | null
  matchupId: string | null
}) {
  const { data } = useViewer()
  const followed = data?.follows
  const viewerFollows = useMemo(
    () => (followed ?? []).map((f) => f.follow),
    [followed],
  )
  // Predictions (CONTEXT.md): open ones, and the Games they depend on.
  const kalshi = useKalshiConnection()
  const predictionList = usePredictions()
  const openPredictions = useMemo(
    () => (predictionList.data ?? []).filter((p) => p.status === 'open'),
    [predictionList.data],
  )
  const predictionGames = useMemo(
    () => predictionGamesOf(openPredictions),
    [openPredictions],
  )
  // Fantasy (CONTEXT.md, "Matchup"): enabled leagues' Matchups, and the
  // Players starting on either side.
  const fantasyConnection = useFantasyConnected()
  const fantasy = useFantasy()
  const fantasyLeagues = useMemo(
    () => matchupLeagues(fantasy.data ?? []),
    [fantasy.data],
  )
  const fantasyPlayers = useMemo(
    () => fantasyStartersOf(fantasyLeagues),
    [fantasyLeagues],
  )
  const selectedMatchup = matchupId
    ? (fantasyLeagues.find((l) => l.id === matchupId) ?? null)
    : null
  const selectedPrediction = predictionId
    ? (predictionList.data?.find((p) => p.id === predictionId) ?? null)
    : null
  // The Scope from the link, else the one the Viewer last chose (on this
  // device), else their default: Following for a Viewer who follows
  // something, else All (CONTEXT.md, "Scope").
  const storedScope = useDeviceValue(readStoredScope, undefined)
  useEffect(() => {
    if (requestedScope) storeScope(requestedScope)
  }, [requestedScope])
  const scope: Scope = chooseScope({
    requested: requestedScope,
    stored: storedScope,
    viewerFollows,
    predictionId,
    matchupId,
  })
  // The Viewer's row in their order, hidden items left out; All covers
  // the visible Leagues.
  const settings = data?.leagues ?? DEFAULT_LEAGUE_SETTINGS
  const rowItems = useMemo(() => visibleRowItems(settings), [settings])
  const leagues = useMemo(() => visibleLeagues(settings), [settings])
  // The college Games and Teams the Viewer opted into (CONTEXT.md,
  // "Opt-in"): an open Prediction's Games, and their followed Teams. All
  // and a college League's Scope cover only these of college's Games.
  const optIns = useMemo(
    () => optInsOf(openPredictions, followed ?? []),
    [openPredictions, followed],
  )
  // What the feed reads: the Scope, or the one Prediction or Matchup it is
  // narrowed to, which the server turns into Follows from what it knows
  // of the Viewer (coverScope), with what an empty one still needs
  // (`setup`, on the page). The cache key is what those Follows depend on,
  // so the page is read again when one of them changes here (a Follow, a
  // Prediction, a Starter).
  const source = useMemo((): TimelineSource => {
    const read: TimelineScope = predictionId
      ? `prediction:${predictionId}`
      : matchupId
        ? `matchup:${matchupId}`
        : scope
    return {
      scope: read,
      basis: predictionId
        ? '' // A Prediction's Legs don't change.
        : matchupId
          ? JSON.stringify(
              selectedMatchup ? fantasyStartersOf([selectedMatchup]) : null,
            )
          : scopeBasisKey(scope, {
              viewerFollows,
              leagues,
              predictionGames,
              fantasyPlayers,
              optIns,
            }),
    }
  }, [
    predictionId,
    matchupId,
    selectedMatchup,
    scope,
    viewerFollows,
    leagues,
    predictionGames,
    fantasyPlayers,
    optIns,
  ])
  // Stakes: what a page's tags were read from, once both lists are in.
  const predictionsLoading =
    kalshi.isPending || (Boolean(kalshi.data) && predictionList.isPending)
  const fantasyLoading =
    fantasyConnection.pending ||
    (fantasyConnection.connected && fantasy.isPending)
  useStakesRefresh(
    fantasyLeagues,
    openPredictions,
    !predictionsLoading && !fantasyLoading,
  )
  const navigate = useNavigate()
  /** Select a Prediction (narrowing the Timeline to it), or clear it. */
  const selectPrediction = useCallback(
    (id: string | null) =>
      void navigate({
        to: '/',
        search: (prev) => ({
          ...prev,
          scope: 'predictions',
          prediction: id ?? undefined,
          matchup: undefined,
          game: undefined,
          play: undefined,
        }),
        viewTransition: true,
        resetScroll: false,
      }),
    [navigate],
  )
  /** Select a Fantasy Matchup (narrowing the Timeline to it), or clear it. */
  const selectMatchup = useCallback(
    (id: string | null) =>
      void navigate({
        to: '/',
        search: (prev) => ({
          ...prev,
          scope: 'fantasy',
          matchup: id ?? undefined,
          prediction: undefined,
          game: undefined,
          play: undefined,
        }),
        viewTransition: true,
        resetScroll: false,
      }),
    [navigate],
  )

  return {
    scope,
    /** The Viewer's Predictions are still being read. */
    predictionsLoading,
    /** Their Fantasy leagues are still being read. */
    fantasyLoading,
    source,
    viewerFollows,
    rowItems,
    leagues,
    kalshi,
    predictionList,
    openPredictions,
    predictionGames,
    optIns,
    selectedPrediction,
    selectPrediction,
    fantasyLeagues,
    /** When they were last read. */
    fantasyUpdatedAt: fantasy.dataUpdatedAt,
    selectedMatchup,
    selectMatchup,
  }
}

export type TimelineScopeState = ReturnType<typeof useTimelineScope>
