/**
 * The Timeline's Scope and what it covers: the Viewer's Follows, their open
 * Predictions and Fantasy Matchups, the one selected (if any), and the
 * Follows the feed is read with. Selecting a Prediction or Matchup is a
 * navigation, so it lives in the URL like the Scope.
 */

import { useNavigate } from '@tanstack/react-router'
import { useCallback, useEffect, useMemo } from 'react'
import {
  matchupFollows,
  predictionFollows,
  readStoredScope,
  storeScope,
} from './timelineScope'
import type { Scope, ScopeSetup } from '@/lib/model/scope'
import type { TimelineSource } from '@/lib/timeline/queries'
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

export type { ScopeSetup } from '@/lib/model/scope'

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
  // A Scope with nothing behind it yet: the Timeline offers to set it up
  // (its nav tab is always there) instead of an empty or borrowed feed.
  const setup: ScopeSetup | null =
    scope === 'following' && viewerFollows.length === 0
      ? 'following'
      : scope === 'predictions' && !kalshi.data && !kalshi.isPending
        ? 'predictions'
        : scope === 'fantasy' &&
            !fantasyConnection.connected &&
            !fantasyConnection.pending
          ? 'fantasy'
          : scope === 'fantasy' &&
              !matchupId &&
              fantasy.isSuccess &&
              fantasyLeagues.length === 0
            ? 'fantasy-matchups'
            : null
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
  // What the feed reads: nothing until the Scope is set up (Following
  // would otherwise borrow All's Follows); one selected Prediction's or
  // Matchup's own Follows; otherwise the Scope itself, which the server
  // turns into Follows from what it knows of the Viewer (coverScope). Its
  // cache key is what those Follows depend on, so the page is read again
  // when one of them changes here (a Follow, a Prediction, a Starter).
  const source = useMemo(
    (): TimelineSource =>
      setup
        ? { follows: [] }
        : selectedPrediction
          ? { follows: predictionFollows(selectedPrediction) }
          : selectedMatchup
            ? { follows: matchupFollows(selectedMatchup) }
            : {
                scope,
                basis: scopeBasisKey(scope, {
                  viewerFollows,
                  leagues,
                  predictionGames,
                  fantasyPlayers,
                  optIns,
                }),
              },
    [
      setup,
      selectedPrediction,
      selectedMatchup,
      scope,
      viewerFollows,
      leagues,
      predictionGames,
      fantasyPlayers,
      optIns,
    ],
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
    setup,
    /** The Viewer's Predictions are still being read. */
    predictionsLoading:
      kalshi.isPending || (Boolean(kalshi.data) && predictionList.isPending),
    /** Their Fantasy leagues are still being read. */
    fantasyLoading:
      fantasyConnection.pending ||
      (fantasyConnection.connected && fantasy.isPending),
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
    selectedMatchup,
    selectMatchup,
  }
}

export type TimelineScopeState = ReturnType<typeof useTimelineScope>
