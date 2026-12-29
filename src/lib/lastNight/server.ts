/** Last night over HTTP for the web, and its query (src/lib/lastNight/read). */

import { queryOptions } from '@tanstack/react-query'
import { createServerFn } from '@tanstack/react-start'
import { dismissLastNight, lastNightInput, readLastNight } from './read'
import type { LastNight } from './read'
import { viewerMiddleware } from '@/lib/viewer/middleware'

export type { LastNight } from './read'

export const getLastNight = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<LastNight> =>
    readLastNight({ db, viewer }),
  )

export const dismissNight = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { sportsDay: string }) => lastNightInput.parse(data))
  .handler(({ data, context: { db, viewer } }) =>
    dismissLastNight({ db, viewer }, data),
  )

/** `today`: a new Sports Day asks again. */
export function lastNightQuery(today: string) {
  return queryOptions({
    queryKey: ['last-night', today] as const,
    queryFn: () => getLastNight(),
    // Results settle, and stats are corrected, through the morning.
    staleTime: 5 * 60_000,
  })
}
