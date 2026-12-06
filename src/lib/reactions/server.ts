/** Reactions over HTTP: a Sports Day's tallies, and setting your own. */

import { createServerFn } from '@tanstack/react-start'
import { z } from 'zod'
import { reactionInput, setReaction as saveReaction } from './actions'
import { myReactionsInput, readDayReactions, readMyReactions } from './read'
import type { ItemReactions } from './model'
import type { MyReactionsPage } from './read'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv } from '@/lib/db'

export type { MyReaction, MyReactionsPage } from './read'

const SPORTS_DAY = z.string().regex(/^\d{4}-\d{2}-\d{2}$/)

/** Every Reaction on a Sports Day's items, tallied for the current Viewer. */
export const getReactions = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { sportsDay: string }) =>
    z.object({ sportsDay: SPORTS_DAY }).parse(data),
  )
  .handler(
    ({
      data,
      context: { db, viewerId },
    }): Promise<Record<string, ItemReactions>> =>
      readDayReactions(db, viewerId, data.sportsDay),
  )

/** React to a Play (replacing your earlier Reaction), or clear it with null. */
export const setReaction = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof reactionInput>) => reactionInput.parse(data))
  .handler(({ data, context: { db, viewer } }) =>
    saveReaction({ db, env: getCloudflareEnv(), viewer }, data),
  )

// The read itself lives in ./read, shared with /api/v1 (docs/adr/0013).
/** The Viewer's own Reactions, newest first, with the Plays they're on. */
export const getMyReactions = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof myReactionsInput>) =>
    myReactionsInput.parse(data),
  )
  .handler(({ data, context: { db, viewer } }): Promise<MyReactionsPage> =>
    readMyReactions({ db, viewer }, data),
  )
