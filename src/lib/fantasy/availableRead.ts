/**
 * A Viewer's league's Available players, read from its provider while they
 * look (never stored): shared by the web's server function (./server.ts)
 * and `GET /api/v1/fantasy/{leagueId}/players` (docs/adr/0013). Server only.
 */

import { readAvailable } from './sync'
import { readAvailable as readSleeperAvailable } from './sleeper/sync'
import type { AvailablePlayers } from './freeAgents'
import type { ViewerContext } from '@/lib/viewer/context'
import type { fantasyLeagues } from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'
import { UserError } from '@/lib/userError'

/** Null when the league isn't the Viewer's; a UserError when the provider fails. */
export async function readAvailablePlayers(
  { db, env, viewer }: ViewerContext,
  row: typeof fantasyLeagues.$inferSelect,
  /** `all`: those a team has, too, each marked with whose they are. */
  who: 'available' | 'all' = 'available',
): Promise<AvailablePlayers | null> {
  if (row.viewerId !== viewer.id) return null
  const provider = row.provider === 'sleeper' ? 'Sleeper' : 'ESPN'
  try {
    return row.provider === 'sleeper'
      ? await readSleeperAvailable(db, row, who)
      : await readAvailable(env, viewer.id, row, who)
  } catch (error) {
    await reportError(env, row.provider, error, {
      viewerId: viewer.id,
      step: 'available-players',
    })
    throw new UserError(
      `Couldn’t read the league’s available players from ${provider}.`,
    )
  }
}
