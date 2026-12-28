/**
 * The Source boundary (CONTEXT.md, "Source"). Each League has exactly one
 * Source at a time; everything outside `src/lib/sources` reaches it through
 * `sourceFor(league)` and sees only the shared model.
 */

import { cbbAdapter } from './cbb'
import { cfbAdapter } from './cfb'
import { mlbAdapter } from './mlb'
import { nbaAdapter } from './nba'
import { nflAdapter } from './nfl'
import { nhlAdapter } from './nhl'
import type { League, SourceAdapter } from '@/lib/model/types'

const ADAPTERS: Partial<Record<League, SourceAdapter>> = {
  mlb: mlbAdapter,
  nba: nbaAdapter,
  nfl: nflAdapter,
  cfb: cfbAdapter,
  cbb: cbbAdapter,
  nhl: nhlAdapter,
}

/** Leagues with a Source wired up. */
export const ACTIVE_LEAGUES = Object.keys(ADAPTERS) as Array<League>

export { fetchPreview } from './espn/preview'
export { fetchStandings } from './espn/standings'
export type { SourceStandings, StandingsTeam } from './espn/standings'
export type { PreviewLeader, SourcePreview } from './espn/preview'

export function sourceFor(league: League): SourceAdapter {
  const adapter = ADAPTERS[league]
  if (!adapter) throw new Error(`No Source for League ${league}`)
  return adapter
}
