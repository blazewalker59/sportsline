/**
 * Stakes for `/live` upserts (docs/adr/0013, "Stakes on the server"): the
 * socket is one for every Viewer, so its items carry no Viewer's `stakes`.
 * A revision keeps the Stakes its item already had; a new item that names
 * a Player is asked for by id (`getTimelineStakes`), a few at a time, and
 * its Stakes are put into every cached page that holds it.
 */

import { timelineDayKey } from './queries'
import type { InfiniteData, QueryClient } from '@tanstack/react-query'
import type { TimelinePage, TimelineStakes } from './server'
import type { TimelineEvent } from '@/lib/model/timeline'

type Pages = InfiniteData<TimelinePage, string | null>

/** Does any cached page of this day say the Viewer has Stakes? */
function anyStakes(queryClient: QueryClient, sportsDay: string): boolean {
  return queryClient
    .getQueriesData<Pages>({ queryKey: timelineDayKey(sportsDay) })
    .some(([, data]) => data?.pages[0]?.hasStakes === true)
}

/**
 * The upserts (already applied) still to tag: naming a Player, held by a
 * cached page without Stakes, and only while the Viewer has Stakes at all.
 */
export function untagged(
  queryClient: QueryClient,
  sportsDay: string,
  events: ReadonlyArray<TimelineEvent>,
): Array<string> {
  if (!anyStakes(queryClient, sportsDay)) return []
  const ids = new Set<string>()
  for (const e of events)
    if (
      e.type === 'upsert' &&
      e.item.stakes === undefined &&
      e.item.kind !== 'milestone' &&
      e.item.players.length > 0
    )
      ids.add(e.item.id)
  if (ids.size === 0) return []
  // Only what a cached page took (its Follows cover it) and holds without
  // Stakes: a revision kept the ones it had.
  const wanted = new Set<string>()
  for (const [, data] of queryClient.getQueriesData<Pages>({
    queryKey: timelineDayKey(sportsDay),
  }))
    for (const page of data?.pages ?? [])
      for (const item of page.items)
        if (ids.has(item.id) && item.stakes === undefined) wanted.add(item.id)
  return [...wanted]
}

/** Put these items' Stakes into every cached page of the day. */
export function applyStakes(
  queryClient: QueryClient,
  sportsDay: string,
  answer: TimelineStakes,
): void {
  const byId = new Map(answer.items.map((i) => [i.id, i.stakes]))
  if (byId.size === 0) return
  for (const [key, data] of queryClient.getQueriesData<Pages>({
    queryKey: timelineDayKey(sportsDay),
  })) {
    if (!data?.pages.some((p) => p.items.some((i) => byId.has(i.id)))) continue
    queryClient.setQueryData<Pages>(key, (old) =>
      old
        ? {
            ...old,
            pages: old.pages.map((p) => ({
              ...p,
              items: p.items.map((i) =>
                byId.has(i.id) && i.stakes === undefined
                  ? { ...i, stakes: byId.get(i.id) }
                  : i,
              ),
            })),
          }
        : old,
    )
  }
}
