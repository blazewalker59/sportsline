/** NHL Source adapter: NHL.com (api-web.nhle.com) plus its stats API. */

import { LIVE_POLL, getJson as jsonFrom, mapPool } from '../pool'
import { seasonYear } from '../common'
import {
  currentClubs,
  parseClubSchedule,
  parseGame,
  parsePlayerLanding,
  parseRoster,
  parseSchedule,
} from './parse'
import type {
  NhlBoxscore,
  NhlClubRoster,
  NhlClubSchedule,
  NhlPlayByPlay,
  NhlPlayerLanding,
  NhlSchedule,
  NhlStandings,
  NhlStatsTeams,
} from './feed'
import type { SourceAdapter } from '@/lib/model/types'

const WEB = 'https://api-web.nhle.com/v1'
const STATS = 'https://api.nhle.com/stats/rest/en'
/** Club rosters in flight at once: 32 clubs, gently. */
const NHL_ROSTER_CONCURRENCY = 3
/** More clubs than this share failing fails the sync (the rest keep theirs). */
const MAX_FAILED_SHARE = 0.25
/**
 * Each poll is two calls (Plays and box score), and NHL.com answers 429 to
 * Workers polling a full slate every 5s; 10s halves that and stays within
 * docs/adr/0001's 5–10s behind.
 */
const LIVE_POLL_SECONDS = 10
const getJson = jsonFrom('NHL')
const pollJson = jsonFrom('NHL', LIVE_POLL)

export const nhlAdapter: SourceAdapter = {
  league: 'nhl',
  source: 'nhl-web',
  async schedule(sportsDay) {
    return parseSchedule(
      await getJson<NhlSchedule>(`${WEB}/schedule/${sportsDay}`),
      sportsDay,
    )
  },
  async snapshot(sourceGameId) {
    const id = encodeURIComponent(sourceGameId)
    let fallback: string | undefined
    const [pbp, box] = await Promise.all([
      pollJson<NhlPlayByPlay>(`${WEB}/gamecenter/${id}/play-by-play`),
      // The box score is a nicety; a failure here must not stop the Plays.
      // Without it the box is only goals from the Plays, so the snapshot
      // says so and LiveGame keeps any full box it already stored.
      pollJson<NhlBoxscore>(`${WEB}/gamecenter/${id}/boxscore`).catch(
        (error: unknown) => {
          fallback = `NHL boxscore unavailable: ${error instanceof Error ? error.message : String(error)}`
          console.warn(`[source] ${fallback}`)
          return null
        },
      ),
    ])
    const game = {
      ...parseGame(pbp, box),
      pollHintSeconds: LIVE_POLL_SECONDS,
    }
    return fallback ? { ...game, fallback, boxPartial: true } : game
  },
  async roster() {
    // Each club's current roster (the stats API's season bios refuse every
    // query since December 2026). A few at a time, since NHL.com answers
    // bursts from Workers with 429 (getJson retries those). A club that
    // still fails keeps its Players' rows as they are; only when many fail
    // is the sync a failure.
    const [teams, standings] = await Promise.all([
      getJson<NhlStatsTeams>(`${STATS}/team`),
      getJson<NhlStandings>(`${WEB}/standings/now`),
    ])
    const clubs = currentClubs(teams, standings)
    const failed: Array<string> = []
    const rosters = new Map<string, NhlClubRoster>()
    await mapPool(clubs, NHL_ROSTER_CONCURRENCY, async ({ triCode }) => {
      try {
        rosters.set(
          triCode,
          await getJson<NhlClubRoster>(
            `${WEB}/roster/${encodeURIComponent(triCode)}/current`,
          ),
        )
      } catch (error) {
        failed.push(triCode)
        console.warn('[roster] NHL club roster unavailable', {
          club: triCode,
          error: error instanceof Error ? error.message : String(error),
        })
      }
    })
    if (clubs.length === 0 || failed.length > clubs.length * MAX_FAILED_SHARE)
      throw new Error(
        `NHL club rosters unavailable for ${failed.length} of ${clubs.length} clubs`,
      )
    return parseRoster(teams, standings, rosters)
  },
  async teamSchedule(team) {
    return parseClubSchedule(
      await getJson<NhlClubSchedule>(
        `${WEB}/club-schedule-season/${encodeURIComponent(team.abbreviation)}/now`,
      ),
    )
  },
  async playerOverview(sourceId) {
    return parsePlayerLanding(
      await getJson<NhlPlayerLanding>(
        `${WEB}/player/${encodeURIComponent(sourceId)}/landing`,
      ),
    )
  },
}

/**
 * This season's and last season's ids ("20262027"): a season's preseason
 * starts in September and its playoffs run into June.
 */
export function nhlSeasons(now: Date): Array<string> {
  const start = seasonYear(now, 8)
  return [`${start}${start + 1}`, `${start - 1}${start}`]
}
