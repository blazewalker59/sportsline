/**
 * Timeline reads over HTTP: the backlog a Viewer loads before the LiveHub
 * socket carries what happens next (docs/adr/0001, "Fan-out").
 */

import { createServerFn } from '@tanstack/react-start'
import { ensureDay, ensureDayInput } from './ensureDay'
import { gamesInput, readGames, readTimeline, timelineInput } from './read'
import { readTimelineChanges, timelineChangesInput } from './changes'
import { readTimelineStakes, timelineStakesInput } from './stakesRead'
import type { z } from 'zod'
import type { EnsuredDay } from './ensureDay'
import type { TimelineStakes } from './stakesRead'
import type { GameSummary } from '@/lib/model/timeline'
import type { TimelinePage } from './read'
import type { TimelineChanges } from './changes'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv } from '@/lib/db'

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

/** Make sure a past Sports Day has its Games (./ensureDay). */
export const ensureSportsDay = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { sportsDay: string }) => ensureDayInput.parse(data))
  .handler(({ data, context: { db } }): Promise<EnsuredDay> =>
    ensureDay({ db, env: getCloudflareEnv() }, data),
  )
