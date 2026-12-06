/**
 * A Team's page: the Team, its season from the Source (results and what's
 * to come), and its roster. Games already stored link to their threads; an
 * older one can be opened on demand (openTeamGame), which backfills it.
 */

import { createServerFn } from '@tanstack/react-start'
import { OpenTeamGameInput, openGame } from './games'
import { readTeamPage, teamIdInput } from './read'
import type { z } from 'zod'
import type { TeamPage } from './read'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv } from '@/lib/db'

export type { RosterPlayer, TeamGame, TeamPage } from './read'

// The read lives in ./read, shared with /api/v1 (docs/adr/0013).
export const getTeamPage = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof teamIdInput>) => teamIdInput.parse(data))
  .handler(({ data, context: { db } }): Promise<TeamPage | null> =>
    readTeamPage({ db, env: getCloudflareEnv() }, data),
  )

/**
 * Open a Game from a Team page that isn't stored yet (openGame): only as
 * far back as a past Sports Day can be backfilled, and a few days ahead.
 */
export const openTeamGame = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof OpenTeamGameInput>) =>
    OpenTeamGameInput.parse(data),
  )
  .handler(({ data, context: { db } }): Promise<{ gameId: string } | null> =>
    openGame({ db, env: getCloudflareEnv() }, data, new Date()),
  )
