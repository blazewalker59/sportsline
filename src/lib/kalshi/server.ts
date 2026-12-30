/**
 * Kalshi over HTTP for the signed-in Viewer: connect a read-only key,
 * disconnect, and sync now. Predictions are read in predictionViews.ts,
 * one Prediction's detail in predictionDetail.ts.
 */

import { createServerFn } from '@tanstack/react-start'
import { z } from 'zod'
import { connectWithKey, disconnectKalshiAs, kalshiKeyIdInput } from './connect'
import { readKalshiConnection } from './read'
import { setChangeDisplayAs } from './changeDisplay'
import type { KalshiConnection } from './read'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv } from '@/lib/db'
import { refreshPredictions } from '@/lib/live/refreshNow'

export type { ChangeDisplay, KalshiConnection } from './read'

// The read lives in ./read, shared with /api/v1 (docs/adr/0013).
export const getKalshiConnection = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<KalshiConnection | null> =>
    readKalshiConnection({ db, viewer }),
  )

/** Connect a Kalshi account with a read-only key (docs/adr/0003, ./connect). */
export const connectKalshi = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { keyId: string; privateKey: string }) =>
    z
      .object({
        keyId: kalshiKeyIdInput,
        privateKey: z.string().min(64).max(10_000),
      })
      .parse(data),
  )
  .handler(({ data, context: { db, viewer } }): Promise<KalshiConnection> =>
    connectWithKey({ db, env: getCloudflareEnv(), viewer }, data),
  )

/** Show Prediction cards' profit or loss in dollars or percent return. */
export const setChangeDisplay = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { display: string }) =>
    z.object({ display: z.enum(['dollars', 'percent']) }).parse(data),
  )
  .handler(async ({ data, context: { db, viewer } }) => {
    const saved = await setChangeDisplayAs(
      { db, viewer },
      { changeDisplay: data.display },
    )
    return saved.changeDisplay
  })

/** Forget Kalshi: its keys, and every Prediction read with them. */
export const disconnectKalshi = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }) =>
    disconnectKalshiAs({ db, env: getCloudflareEnv(), viewer }),
  )

export const syncKalshiNow = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  // The cash out it follows, if it follows one (./cashOutServer).
  .validator((data?: { cashOutId: string }) =>
    z.object({ cashOutId: z.uuid() }).optional().parse(data),
  )
  .handler(({ data, context: { viewerId } }) =>
    refreshPredictions(getCloudflareEnv(), viewerId, data?.cashOutId),
  )
