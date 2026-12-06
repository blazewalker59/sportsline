/**
 * A Player's detail beyond their Plays: their season, recent games and news
 * from the Source, and their Team's Game now (or next) with their line in it.
 */

import { createServerFn } from '@tanstack/react-start'
import { playerIdInput, readPlayerDetail } from './read'
import type { z } from 'zod'
import type { PlayerDetail } from './read'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv } from '@/lib/db'

export type { PlayerDetail, PlayerLine } from './read'

// The read lives in ./read, shared with /api/v1 (docs/adr/0013).
export const getPlayerDetail = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof playerIdInput>) => playerIdInput.parse(data))
  .handler(({ data, context: { db } }): Promise<PlayerDetail | null> =>
    readPlayerDetail({ db, env: getCloudflareEnv() }, data),
  )
