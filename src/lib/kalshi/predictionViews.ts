/**
 * The Viewer's Predictions over HTTP: each with its Odds, Legs and
 * Progress for the Predictions screen, and compactly for their Record
 * (CONTEXT.md). The reads live in ./read, shared with /api/v1
 * (docs/adr/0013).
 */

import { createServerFn } from '@tanstack/react-start'
import { readPredictionRecord, readPredictions } from './read'
import type { RecordEntry } from './record'
import type { PredictionView } from './read'
import { viewerMiddleware } from '@/lib/viewer/middleware'

export type { LegView, PredictionView } from './read'

export const getPredictions = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<Array<PredictionView>> =>
    readPredictions({ db, viewer }),
  )

/**
 * Every Prediction the Viewer has made, compactly, for their Record
 * (record.ts builds it on the device, for any range).
 */
export const getPredictionRecord = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<Array<RecordEntry>> =>
    readPredictionRecord({ db, viewer }),
  )
