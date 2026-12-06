/**
 * Timeline reads over HTTP: the backlog a Viewer loads before the LiveHub
 * socket carries what happens next (docs/adr/0001, "Fan-out").
 */

import { createServerFn } from '@tanstack/react-start'
import { z } from 'zod'
import { BACKFILL_DAYS } from './days'
import { syncPastDay } from './pastDay'
import {
  SPORTS_DAY,
  gamesInput,
  readGames,
  readTimeline,
  timelineInput,
} from './read'
import { readTimelineChanges, timelineChangesInput } from './changes'
import { readTimelineStakes, timelineStakesInput } from './stakesRead'
import type { TimelineStakes } from './stakesRead'
import type { GameSummary } from '@/lib/model/timeline'
import type { TimelinePage } from './read'
import type { TimelineChanges } from './changes'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv, getDb } from '@/lib/db'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'
import { syncLeague } from '@/lib/live/schedule'
import { isRateLimited } from '@/lib/live/pacing'
import { ACTIVE_LEAGUES } from '@/lib/sources'
import { reportError } from '@/lib/ops/errors'

export type { TimelinePage } from './read'
export type { TimelineChanges } from './changes'
export type { TimelineStakes } from './stakesRead'

// The reads themselves live in ./read, shared with /api/v1 (docs/adr/0013).
export const getTimeline = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof timelineInput>) => timelineInput.parse(data))
  .handler(({ data, context: { db, viewer } }): Promise<TimelinePage> =>
    readTimeline({ db, viewer }, data),
  )

/** What changed after a cursor (catch-up after the socket reconnects). */
export const getTimelineChanges = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof timelineChangesInput>) =>
    timelineChangesInput.parse(data),
  )
  .handler(({ data, context: { db, viewer } }): Promise<TimelineChanges> =>
    readTimelineChanges({ db, viewer }, data),
  )

export const getGames = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof gamesInput>) => gamesInput.parse(data))
  .handler(({ data, context: { db, viewer } }): Promise<Array<GameSummary>> =>
    readGames({ db, viewer }, data),
  )

/** What these items did for the Viewer: `/live` upserts carry no Stakes. */
export const getTimelineStakes = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof timelineStakesInput>) =>
    timelineStakesInput.parse(data),
  )
  .handler(({ data, context: { db, viewer } }): Promise<TimelineStakes> =>
    readTimelineStakes({ db, viewer }, data),
  )

/**
 * Make sure a past Sports Day has its Games: if none are stored, sync that
 * day's schedules so each finished Game is backfilled once. Idempotent; a
 * League found to have no Games that day isn't asked again for a while
 * (./pastDay). Returns how many Games the day has after the sync.
 */
export const ensureSportsDay = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { sportsDay: string }) =>
    z.object({ sportsDay: SPORTS_DAY }).parse(data),
  )
  .handler(async ({ data }): Promise<{ games: number; loading: boolean }> => {
    const now = new Date()
    const today = sportsDayOf(now)
    const oldest = shiftSportsDay(today, -BACKFILL_DAYS)
    if (data.sportsDay >= today || data.sportsDay < oldest) {
      return { games: 0, loading: false }
    }
    const env = getCloudflareEnv()
    const result = await syncPastDay(
      getDb(),
      data.sportsDay,
      now,
      ACTIVE_LEAGUES,
      (league) => syncLeague(env, league, data.sportsDay, now),
    )
    // A rate limit clears itself; the next open tries that League again.
    for (const failure of result.failures) {
      if (!isRateLimited(failure))
        await reportError(env, 'schedule', failure, {
          sportsDay: data.sportsDay,
        })
    }
    return { games: result.games, loading: result.synced && result.games > 0 }
  })
