/**
 * The Live Activity settings for the web (docs/adr/0014); `/api/v1` runs
 * the same functions (./read).
 */

import { createServerFn } from '@tanstack/react-start'
import {
  liveActivityInput,
  readLiveActivity,
  saveLiveActivity,
  testLiveActivity,
} from './read'
import type { z } from 'zod'
import type { LiveActivityTest, LiveActivityView } from './schema'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv } from '@/lib/db'

export const getLiveActivity = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<LiveActivityView> =>
    readLiveActivity({ db, viewer, env: getCloudflareEnv() }),
  )

export const setLiveActivity = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof liveActivityInput>) =>
    liveActivityInput.parse(data),
  )
  .handler(({ data, context: { db, viewer } }): Promise<LiveActivityView> =>
    saveLiveActivity({ db, viewer, env: getCloudflareEnv() }, data),
  )

export const sendLiveActivityTest = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<LiveActivityTest> =>
    testLiveActivity({ db, viewer, env: getCloudflareEnv() }),
  )
