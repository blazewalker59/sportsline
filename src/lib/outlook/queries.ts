/**
 * The Outlook on the client: its query, and when it's read again. `/live`
 * is one socket for everyone and carries no Viewer's needs, so a play or a
 * score in a Game they have something in asks for it again, a burst at a
 * time (docs/adr/0013, "The Outlook"). Nothing polls.
 */

import {
  keepPreviousData,
  queryOptions,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { useEffect, useRef } from 'react'
import { getOutlook } from './server'
import type { QueryClient } from '@tanstack/react-query'
import type { GameSummary, TimelineEvent } from '@/lib/model/timeline'
import type { GamesFilter } from '@/lib/model/scope'

const OUTLOOK_KEY = ['outlook'] as const

export function outlookQuery(filter: GamesFilter) {
  const scope =
    filter === 'all' || filter === 'following' ? filter : `league:${filter}`
  return queryOptions({
    queryKey: [...OUTLOOK_KEY, scope],
    queryFn: () => getOutlook({ data: { scope } }),
    staleTime: 5_000,
  })
}

/** Read it again, wherever it's on screen. */
export const refreshOutlook = (queryClient: QueryClient) =>
  queryClient.invalidateQueries({ queryKey: OUTLOOK_KEY })

export function useOutlook(
  filter: GamesFilter,
  {
    enabled,
    basis,
  }: {
    enabled: boolean
    /** When the Viewer's own lists were last read: newer, and it's older. */
    basis: number
  },
) {
  const queryClient = useQueryClient()
  const query = useQuery({
    ...outlookQuery(filter),
    enabled,
    placeholderData: keepPreviousData,
  })
  const last = useRef(basis)
  useEffect(() => {
    const before = last.current
    last.current = basis
    // The first read of the lists says nothing new.
    if (enabled && before > 0 && basis > before)
      void refreshOutlook(queryClient)
  }, [basis, enabled, queryClient])
  return query
}

/** At most this often, however fast the plays come. */
export const OUTLOOK_EVERY_MS = 4_000

/** Do these events touch a Game the Viewer has a Prediction or Starter in? */
export function movesOutlook(
  events: ReadonlyArray<TimelineEvent>,
  games: ReadonlyArray<Pick<GameSummary, 'id' | 'stakes'>>,
): boolean {
  const staked = new Set(
    games
      .filter((g) =>
        g.stakes?.some((s) => s === 'prediction' || s === 'fantasy'),
      )
      .map((g) => g.id),
  )
  return events.some((e) =>
    staked.has(
      e.type === 'upsert'
        ? e.item.gameId
        : e.type === 'remove'
          ? e.gameId
          : e.game.id,
    ),
  )
}
