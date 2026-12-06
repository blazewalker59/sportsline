/** A Player's page: who they are and the Plays naming them, newest first. */

import { createServerFn } from '@tanstack/react-start'
import { playerPageInput, readPlayerPage } from './read'
import type { z } from 'zod'
import type { PlayerPage } from './read'
import { viewerMiddleware } from '@/lib/viewer/middleware'

export type { PlayerPage, PlayerProfile } from './read'

// The read lives in ./read, shared with /api/v1 (docs/adr/0013).
export const getPlayerPage = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof playerPageInput>) =>
    playerPageInput.parse(data),
  )
  .handler(({ data, context: { db } }): Promise<PlayerPage | null> =>
    readPlayerPage({ db }, data),
  )
