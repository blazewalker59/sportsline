/**
 * Drill-in reads (CONTEXT.md, "Game Detail", "Play Detail"), all from D1:
 * LiveGame keeps each Game's row, box score and Plays current.
 */

import { createServerFn } from '@tanstack/react-start'
import { gameDetailInput, readGameDetail } from './read'
import { playDetailInput, readPlayDetail } from './playDetail'
import type { z } from 'zod'
import type { GameDetail } from './read'
import type { PlayDetail } from './playDetail'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv } from '@/lib/db'

export type { GameDetail } from './read'
export type { PlayDetail } from './playDetail'

// The reads live in ./read and ./playDetail, shared with /api/v1
// (docs/adr/0013).
export const getGameDetail = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof gameDetailInput>) =>
    gameDetailInput.parse(data),
  )
  .handler(({ data, context: { db, viewer } }): Promise<GameDetail | null> =>
    readGameDetail({ db, env: getCloudflareEnv(), viewer }, data),
  )

export const getPlayDetail = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof playDetailInput>) =>
    playDetailInput.parse(data),
  )
  .handler(({ data, context: { db } }): Promise<PlayDetail | null> =>
    readPlayDetail({ db }, data),
  )
