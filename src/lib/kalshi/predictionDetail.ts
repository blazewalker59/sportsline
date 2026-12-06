/**
 * One Prediction's whole life for its sheet, over HTTP: its Odds since it
 * was made and the Scoring Plays that moved them. The read lives in
 * ./detailRead, shared with `/api/v1/predictions/{id}` (docs/adr/0013).
 */

import { createServerFn } from '@tanstack/react-start'
import { predictionDetailInput, readPredictionDetail } from './detailRead'
import type { PredictionDetail } from './detailRead'
import { viewerMiddleware } from '@/lib/viewer/middleware'

export type { PredictionDetail, PredictionMove } from './detailRead'

/**
 * One Prediction's whole life for its sheet: the odds on the Viewer's side
 * since it was made (kalshi_prices, a point a minute while it's open) and
 * the Scoring Plays in its Games over that time.
 */
export const getPredictionDetail = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { id: string }) =>
    predictionDetailInput.pick({ id: true }).parse(data),
  )
  .handler(
    ({ data, context: { db, viewer } }): Promise<PredictionDetail | null> =>
      readPredictionDetail({ db, viewer }, { id: data.id, window: 'life' }),
  )
