/** A League's Standings for the web: the read is ./read, shared with /api/v1. */

import { createServerFn } from '@tanstack/react-start'
import { readStandings, standingsInput } from './read'
import type { z } from 'zod'
import type { Standings } from './read'
import { getCloudflareEnv } from '@/lib/db'
import { viewerMiddleware } from '@/lib/viewer/middleware'

export type { Standings } from './read'

export const getStandings = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof standingsInput>) =>
    standingsInput.parse(data),
  )
  .handler(({ data, context: { db } }): Promise<Standings> =>
    readStandings({ db, env: getCloudflareEnv() }, data),
  )
