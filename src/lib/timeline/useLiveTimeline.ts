/**
 * The Viewer's Timeline for one Sports Day, from the query cache so moving
 * between days (and back) never starts from blank: pages and Games are
 * cached per day, today's stay live from the LiveHub socket, and the
 * neighbouring days are prefetched. Routine Plays are always fetched;
 * "Highlights" is a filter on the client, so toggling it is instant.
 */

import {
  keepPreviousData,
  useInfiniteQuery,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { useCallback, useEffect, useMemo, useRef } from 'react'
import {
  applyEventsToPages,
  emptyState,
  orderedGames,
  orderedItems,
  withGames,
  withItems,
} from './merge'
import {
  gamesKey,
  gamesQuery,
  timelineDayKey,
  timelineKey,
  timelineQuery,
  timelineSourceKey,
} from './queries'
import { useHubSocket } from './useHubSocket'
import { getTimelineChanges, getTimelineStakes } from './server'
import { applyStakes, untagged } from './liveStakes'
import type { InfiniteData, QueryClient } from '@tanstack/react-query'
import type { TimelineSource } from './queries'
import type { TimelinePage } from './server'
import type { Follow, GameSummary, TimelineEvent } from '@/lib/model/timeline'
import {
  DEFAULT_FOLLOWS,
  followsFromParam,
  followsToParam,
  matchesFilter,
} from '@/lib/model/timeline'
import { shiftSportsDay } from '@/lib/model/sportsDay'
import { applyEventsToGames } from '@/lib/games/queries'
import {
  OUTLOOK_EVERY_MS,
  movesOutlook,
  refreshOutlook,
} from '@/lib/outlook/queries'

export type { Connection } from './useHubSocket'

const ALL_PARAM = followsToParam(DEFAULT_FOLLOWS)

type Pages = InfiniteData<TimelinePage, string | null>

/**
 * The Follows a cached Timeline was read with: what the server says it
 * read (a Scope's, resolved there); nothing before its first page.
 */
function pagesFollows(pages: Pages | undefined) {
  return followsFromParam(pages?.pages[0]?.follows)
}

/**
 * Hand the socket's events to everything cached for the day: each Scope's
 * pages take the events its Follows cover, the day's Games their updates,
 * and any open Game (useLiveGame) its own Plays.
 */
export function applyLiveEvents(
  queryClient: QueryClient,
  sportsDay: string,
  events: ReadonlyArray<TimelineEvent>,
): void {
  for (const [key, data] of queryClient.getQueriesData<Pages>({
    queryKey: timelineDayKey(sportsDay),
  })) {
    const filter = { follows: pagesFollows(data), includeRoutine: true }
    const mine = events.filter(
      (e) => e.type !== 'upsert' || matchesFilter(e.item, filter),
    )
    if (mine.length === 0) continue
    queryClient.setQueryData<Pages>(key, (old) =>
      old ? { ...old, pages: applyEventsToPages(old.pages, mine) } : old,
    )
  }
  const gameEvents = events.flatMap((e) => (e.type === 'game' ? [e.game] : []))
  if (gameEvents.length > 0) {
    queryClient.setQueryData<Array<GameSummary>>(gamesKey(sportsDay), (old) => {
      const byId = new Map((old ?? []).map((g) => [g.id, g]))
      for (const g of gameEvents)
        if (g.sportsDay === sportsDay)
          // A frame carries no Viewer's Stakes: keep the ones read.
          byId.set(g.id, { ...g, stakes: g.stakes ?? byId.get(g.id)?.stakes })
      return [...byId.values()]
    })
  }
  applyEventsToGames(queryClient, events)
}

/** How long a burst of `/live` upserts settles before asking their Stakes. */
const STAKES_DELAY_MS = 400
/** Items asked for at once (`/timeline/stakes` takes up to 100). */
const STAKES_BATCH = 100

/** Catch-up answers read in one go before reading the day again instead. */
const CATCH_UP_PAGES = 5

/**
 * Apply what changed on a Sports Day after a cursor (docs/adr/0013,
 * "Catch-up") to everything cached for it, as the socket's events are.
 * The cursor reached, or null when the gap can't be filled that way (the
 * cursor is past the change log's keeping, or there's too much): then
 * read the day again (refetchMissed).
 */
export async function catchUp(
  queryClient: QueryClient,
  sportsDay: string,
  since: number,
): Promise<number | null> {
  let cursor = since
  for (let i = 0; i < CATCH_UP_PAGES; i++) {
    const answer = await getTimelineChanges({
      data: { since: cursor, sportsDay },
    })
    if (answer.reset) return null
    applyLiveEvents(queryClient, sportsDay, answer.changes)
    cursor = answer.cursor
    if (!answer.more) return cursor
  }
  return null
}

/** The highest cursor among events (null: none carries one). */
function highestSeq(events: ReadonlyArray<TimelineEvent>): number | null {
  let top: number | null = null
  for (const e of events)
    if (e.seq !== undefined && (top === null || e.seq > top)) top = e.seq
  return top
}

/** After a dropped connection: read again whatever the socket missed. */
export function refetchMissed(
  queryClient: QueryClient,
  sportsDay: string,
): Promise<unknown> {
  return Promise.all([
    queryClient.invalidateQueries({ queryKey: timelineDayKey(sportsDay) }),
    queryClient.invalidateQueries({ queryKey: gamesKey(sportsDay) }),
    queryClient.invalidateQueries({ queryKey: ['game'] }),
  ])
}

export function useLiveTimeline(
  source: TimelineSource,
  sportsDay: string,
  today: string,
) {
  const sourceKey = timelineSourceKey(source)
  const queryClient = useQueryClient()
  const live = sportsDay === today

  const pages = useInfiniteQuery({
    ...timelineQuery(sportsDay, source),
    // Keep the day on screen until the next one arrives (no blank flash).
    placeholderData: keepPreviousData,
  })
  const games = useQuery({
    ...gamesQuery(sportsDay),
    placeholderData: keepPreviousData,
  })

  // Warm the neighbouring days so stepping between them is instant.
  useEffect(() => {
    const id = setTimeout(() => {
      for (const day of [
        shiftSportsDay(sportsDay, -1),
        shiftSportsDay(sportsDay, 1),
      ]) {
        if (day > today) continue
        void queryClient.prefetchInfiniteQuery(timelineQuery(day, source))
        void queryClient.prefetchQuery(gamesQuery(day))
      }
    }, 400)
    return () => clearTimeout(id)
    // The key stands for the source.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [queryClient, sportsDay, today, sourceKey])

  const reload = useCallback(async () => {
    await Promise.all([
      queryClient.invalidateQueries({
        queryKey: timelineKey(sportsDay, sourceKey),
      }),
      queryClient.invalidateQueries({ queryKey: gamesKey(sportsDay) }),
    ])
  }, [queryClient, sportsDay, sourceKey])

  // Catch-up (docs/adr/0013): `applied` is the cursor every cached Scope
  // for today is current to (null until the first page says), `seen` the
  // highest one the socket has brought.
  const applied = useRef<number | null>(null)
  const seen = useRef(0)
  const advance = useCallback((cursor: number) => {
    applied.current = Math.max(applied.current ?? 0, cursor)
  }, [])
  /** Fill the gap since `since`; read the day again if that can't. */
  const fill = useCallback(
    async (since: number | null) => {
      void refreshOutlook(queryClient)
      const reached =
        since === null
          ? null
          : await catchUp(queryClient, sportsDay, since).catch(() => null)
      if (reached === null) await refetchMissed(queryClient, sportsDay)
      else advance(reached)
    },
    [queryClient, sportsDay, advance],
  )
  // A page read before events it doesn't hold reached the socket (they had
  // nowhere to go yet): catch it up from its own cursor.
  const pageCursor =
    live && !pages.isPlaceholderData ? pages.data?.pages[0]?.cursor : undefined
  useEffect(() => {
    if (pageCursor === undefined) return
    if (applied.current === null) applied.current = pageCursor
    if (seen.current > pageCursor) void fill(pageCursor)
  }, [pageCursor, fill])

  // `/live` upserts carry no Viewer's Stakes: new ones naming a Player are
  // asked for together, once the socket's burst settles.
  const toTag = useRef(new Set<string>())
  const tagTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const tagLater = useCallback(
    (ids: ReadonlyArray<string>) => {
      for (const id of ids) toTag.current.add(id)
      if (tagTimer.current !== null || toTag.current.size === 0) return
      tagTimer.current = setTimeout(() => {
        tagTimer.current = null
        const batch = [...toTag.current].slice(0, STAKES_BATCH)
        for (const id of batch) toTag.current.delete(id)
        void getTimelineStakes({ data: { items: batch.join(',') } })
          .then((answer) => applyStakes(queryClient, sportsDay, answer))
          // Untagged is how it was read: the next page read tags it.
          .catch(() => undefined)
          .finally(() => tagLater([]))
      }, STAKES_DELAY_MS)
    },
    [queryClient, sportsDay],
  )
  useEffect(
    () => () => {
      if (tagTimer.current !== null) clearTimeout(tagTimer.current)
      tagTimer.current = null
      toTag.current.clear()
    },
    [sportsDay],
  )

  // Nor does `/live` say what the Viewer needs from a Game: when one they
  // have something in moves, the Outlook is read again, if it's showing.
  const outlookTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const outlookLater = useCallback(
    (events: ReadonlyArray<TimelineEvent>) => {
      if (outlookTimer.current !== null) return
      const day = queryClient.getQueryData<Array<GameSummary>>(
        gamesKey(sportsDay),
      )
      if (!movesOutlook(events, day ?? [])) return
      outlookTimer.current = setTimeout(() => {
        outlookTimer.current = null
        void refreshOutlook(queryClient)
      }, OUTLOOK_EVERY_MS)
    },
    [queryClient, sportsDay],
  )
  useEffect(
    () => () => {
      if (outlookTimer.current !== null) clearTimeout(outlookTimer.current)
      outlookTimer.current = null
    },
    [sportsDay],
  )

  // One live connection for every League; each cached Scope for this day
  // takes the events its Follows cover, so switching Scope never reconnects
  // and every cached Scope stays current.
  const connection = useHubSocket(
    live
      ? new URLSearchParams({ follows: ALL_PARAM, routine: '1' }).toString()
      : null,
    (events) => {
      applyLiveEvents(queryClient, sportsDay, events)
      tagLater(untagged(queryClient, sportsDay, events))
      outlookLater(events)
      const top = highestSeq(events)
      if (top !== null) {
        seen.current = Math.max(seen.current, top)
        if (applied.current !== null) advance(top)
      }
    },
    // Back after a drop: what was missed since the last cursor applied.
    () => void fill(applied.current),
    // Connected: what changed between reading the page and connecting.
    () => {
      if (applied.current !== null) void fill(applied.current)
    },
  )

  // Placeholder data is the previous day's: don't present it as this one's.
  const showingDay = !pages.isPlaceholderData
  // What this Timeline covers: what the server turned its Scope into
  // (nothing until the first page is in).
  const readFollows = showingDay ? pages.data?.pages[0]?.follows : undefined
  const follows = useMemo(
    (): ReadonlyArray<Follow> => followsFromParam(readFollows),
    [readFollows],
  )
  const items = useMemo(
    () =>
      orderedItems(
        withItems(
          emptyState(sportsDay),
          showingDay ? (pages.data?.pages.flatMap((p) => p.items) ?? []) : [],
        ),
      ),
    [pages.data, sportsDay, showingDay],
  )
  const previousItems = useMemo(
    () => (showingDay ? [] : (pages.data?.pages.flatMap((p) => p.items) ?? [])),
    [pages.data, showingDay],
  )
  const gameList = useMemo(
    () =>
      orderedGames(
        withGames(
          emptyState(sportsDay),
          games.isPlaceholderData ? [] : (games.data ?? []),
        ),
      ),
    [games.data, games.isPlaceholderData, sportsDay],
  )

  const first = showingDay ? pages.data?.pages[0] : undefined
  return {
    items,
    /** The Follows this Timeline covers (a Scope's, as the server read it). */
    follows,
    /**
     * What the Scope still needs before it shows anything, as the server
     * read it (null until the page is in, and when nothing).
     */
    setup: first?.setup ?? null,
    /** The Viewer has Stakes for "Mine" to keep (the server's say). */
    hasStakes: first?.hasStakes === true,
    /** There's something for Need to speak of (the server's say). */
    hasOutlook: first?.hasOutlook === true,
    /** The previous day's items while this day loads, to show dimmed. */
    previousItems,
    previousGames: games.isPlaceholderData ? (games.data ?? []) : [],
    games: gameList,
    // A failed load isn't loading: the Timeline shows the error instead of
    // staying dimmed.
    loading: !pages.isError && (pages.isPlaceholderData || pages.isPending),
    error: pages.isError,
    connection: live ? connection : ('live' as const),
    hasMore: Boolean(pages.hasNextPage),
    loadingMore: pages.isFetchingNextPage,
    loadMore: () => void pages.fetchNextPage(),
    reload,
  }
}
