/** NFL Source adapter: ESPN's public site and core APIs. */

import { LIVE_POLL, getJson as jsonFrom } from '../pool'
import { espnRosters, fetchTeamSchedule } from '../espn/common'
import { espnAthleteOverview } from '../espn/athlete'
import { drivePlays, parseGame, parseRoster, parseScoreboard } from './parse'
import type { NflCorePlays, NflRoster, NflSummary } from './feed'
import type { EspnScoreboard } from '../espn/common'
import type { GameSnapshot, SourceAdapter } from '@/lib/model/types'
import type { FootballLeague } from './parse'
import { isRefused } from '@/lib/live/pacing'

const SITE = 'https://site.api.espn.com/apis/site/v2/sports/football/nfl'
const CORE = 'https://sports.core.api.espn.com/v2/sports/football/leagues/nfl'
const getJson = jsonFrom('ESPN')
const pollJson = jsonFrom('ESPN', LIVE_POLL)

/** Once ESPN's core API refuses (403), it isn't asked again for this long. */
export const CORE_REFUSED_MS = 30 * 60_000

/**
 * ESPN's core API refusing Workers, by its base URL: until when it's left
 * alone, and the refusal it gave. Kept per isolate (each LiveGame's), so a
 * refused core API costs one call per half hour instead of one a poll.
 */
const coreRefused = new Map<string, { until: number; message: string }>()

/** Forget every refusal (tests). */
export function forgetCoreRefusals(): void {
  coreRefused.clear()
}

/**
 * An NFL or college game: the summary, and the core API's plays for who
 * was involved. ESPN's core API refuses Workers at times: then the
 * summary's own plays stand in, without anyone involved, rather than the
 * game going dark, and the snapshot says it fell back. A 403 isn't asked
 * again for CORE_REFUSED_MS; other failures are retried the next poll.
 */
export async function footballSnapshot(
  site: string,
  core: string,
  sourceGameId: string,
  league: FootballLeague = 'nfl',
): Promise<GameSnapshot> {
  const id = encodeURIComponent(sourceGameId)
  let fallback: string | undefined
  const refused = coreRefused.get(core)
  const skipCore = refused !== undefined && Date.now() < refused.until
  if (skipCore) fallback = `ESPN core plays unavailable: ${refused.message}`
  const [summary, plays] = await Promise.all([
    pollJson<NflSummary>(`${site}/summary?event=${id}`),
    skipCore
      ? Promise.resolve(null)
      : pollJson<NflCorePlays>(
          `${core}/events/${id}/competitions/${id}/plays?limit=500`,
        ).then(
          (result) => {
            coreRefused.delete(core)
            return result
          },
          (error: unknown) => {
            const message =
              error instanceof Error ? error.message : String(error)
            if (isRefused(error))
              coreRefused.set(core, {
                until: Date.now() + CORE_REFUSED_MS,
                message,
              })
            fallback = `ESPN core plays unavailable: ${message}`
            console.warn(`[source] ${fallback}`)
            return null
          },
        ),
  ])
  const game = parseGame(summary, plays ?? drivePlays(summary), league)
  return fallback ? { ...game, fallback } : game
}

export const nflAdapter: SourceAdapter = {
  league: 'nfl',
  source: 'espn',
  async schedule(sportsDay) {
    const scoreboard = await getJson<EspnScoreboard>(
      `${SITE}/scoreboard?dates=${sportsDay.replaceAll('-', '')}`,
    )
    return parseScoreboard(scoreboard)
  },
  async snapshot(sourceGameId) {
    return footballSnapshot(SITE, CORE, sourceGameId)
  },
  async roster() {
    const { teams, rosters } = await espnRosters<NflRoster>(SITE, getJson)
    return parseRoster(teams, rosters)
  },
  teamSchedule(team) {
    return fetchTeamSchedule(SITE, team.sourceId, 'nfl', getJson)
  },
  playerOverview(sourceId, teamSourceId) {
    return espnAthleteOverview('football/nfl', sourceId, teamSourceId, getJson)
  },
}
