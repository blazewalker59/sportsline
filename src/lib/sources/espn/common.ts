/**
 * What ESPN's site API looks like the same across Leagues (NFL, college
 * football and NBA all use it): game status, quarters and their ends, team
 * identity and logos, rosters, and the daily scoreboard.
 */

import { finalMilestone, scoreLine } from '../common'
import { ROSTER_CONCURRENCY, mapPool } from '../pool'
import type {
  GameStatus,
  League,
  Pause,
  ScheduledGame,
  Score,
  SourceMilestone,
  SourceTeam,
} from '@/lib/model/types'
import type { Conference } from '@/lib/model/leagues'
import { sportsDayOf } from '@/lib/model/sportsDay'

/** Every League on ESPN's site API, whatever its Source here. */
export const ESPN_PATHS: Record<League, string> = {
  nba: 'basketball/nba',
  nfl: 'football/nfl',
  nhl: 'hockey/nhl',
  mlb: 'baseball/mlb',
  cfb: 'football/college-football',
  cbb: 'basketball/mens-college-basketball',
}

export type EspnLeague = Extract<League, 'nfl' | 'cfb' | 'nba' | 'cbb'>

export interface EspnStatus {
  period?: number
  displayClock?: string
  type?: { name?: string; state?: 'pre' | 'in' | 'post'; detail?: string }
}

export interface EspnCompetitor {
  id: string
  homeAway: 'home' | 'away'
  score?: string
  team: {
    id: string
    abbreviation?: string
    displayName?: string
    name?: string
    /** College football only: the team's conference (scoreboard)… */
    conferenceId?: string
    /** …or its group (game summary). */
    groups?: { id?: string }
  }
  linescores?: Array<{ displayValue?: string }>
  /** College football rankings: the summary's `rank`, the scoreboard's curatedRank (99 when unranked). */
  rank?: number
  curatedRank?: { current?: number }
}

/** A game summary's header (`/summary?event=`), the same for every ESPN League. */
export interface EspnSummaryHeader {
  id: string
  competitions: Array<{
    date: string
    status: EspnStatus
    competitors: Array<EspnCompetitor>
  }>
}

/** ESPN's own chances, a point a play; the last is now's. */
export type EspnWinProbability = Array<{ homeWinPercentage?: number }>

/** The home side's chance to win now, while a Game is on. */
export function homeWinChance(
  points: EspnWinProbability | undefined,
  live: boolean,
): { homeWinChance?: number } {
  const chance = live ? points?.at(-1)?.homeWinPercentage : undefined
  return typeof chance === 'number' && chance >= 0 && chance <= 1
    ? { homeWinChance: chance }
    : {}
}

/** ESPN's site-API scoreboard, the same shape for NFL, college football and NBA. */
export interface EspnScoreboard {
  events?: Array<{
    id: string
    date: string
    status?: EspnStatus
    competitions?: Array<{ competitors?: Array<EspnCompetitor> }>
  }>
}

/** ESPN's site-API team list, the same shape for NFL, college football and NBA. */
export interface EspnTeams {
  sports?: Array<{
    leagues?: Array<{
      teams?: Array<{
        team: { id: string; abbreviation?: string; displayName?: string }
      }>
    }>
  }>
}

/**
 * A live Game's break in play, from ESPN's status: halftime is long; the end
 * of a quarter (or of regulation, before overtime) is short.
 */
export function espnPause(status: EspnStatus | undefined): Pause | undefined {
  if (status?.type?.state !== 'in') return undefined
  switch (status.type.name) {
    case 'STATUS_HALFTIME':
      return 'long'
    case 'STATUS_END_PERIOD':
      return 'short'
    default:
      return undefined
  }
}

export function mapStatus(status: EspnStatus | undefined): GameStatus {
  const name = status?.type?.name ?? ''
  if (/POSTPONED|CANCELED|CANCELLED/.test(name)) return 'postponed'
  if (/DELAY|SUSPENDED/.test(name)) return 'delayed'
  switch (status?.type?.state) {
    case 'in':
      return 'live'
    case 'post':
      return 'final'
    default:
      return 'scheduled'
  }
}

export function quarterLabel(period: number): string {
  return period <= 4 ? `Q${period}` : period === 5 ? 'OT' : `${period - 4}OT`
}

/** How a League's periods run: four quarters, or college basketball's halves. */
export interface PeriodFormat {
  /** Periods in regulation; any after are overtime. */
  regulation: number
  /** The period's short name: "Q3", "H2", "OT", "2OT". */
  label: (period: number) => string
  /** The period that ends at halftime. */
  halftimeAfter: number
}

export const QUARTERS: PeriodFormat = {
  regulation: 4,
  label: quarterLabel,
  halftimeAfter: 2,
}

/** College basketball: two 20-minute halves, then overtimes. */
export const HALVES: PeriodFormat = {
  regulation: 2,
  label: (p) => (p <= 2 ? `H${p}` : p === 3 ? 'OT' : `${p - 2}OT`),
  halftimeAfter: 1,
}

/**
 * ESPN's end-of-period row as a Game Milestone: the end of a quarter
 * ("End of Q1", or "Halftime"), or for the game's end, the Final.
 */
export function periodEndMilestone(
  teams: { away: SourceTeam; home: SourceTeam },
  end: {
    period: number
    final: boolean
    halftime: boolean
    sequence: number
    occurredAt: string
    score: Score
  },
  format: PeriodFormat = QUARTERS,
): SourceMilestone {
  const { period, score, occurredAt } = end
  if (end.final) {
    const label = period > format.regulation ? 'Final/OT' : 'Final'
    return finalMilestone(teams, { label, occurredAt, score })
  }
  const label = end.halftime ? 'Halftime' : `End of ${format.label(period)}`
  return {
    kind: 'milestone',
    milestone: 'segment_end',
    key: `end:${period}`,
    sequence: end.sequence,
    occurredAt,
    segmentLabel: format.label(period),
    score,
    description: `${label}: ${scoreLine(teams, score)}`,
  }
}

/** ESPN's dark-background logo, resized: the originals are ~100 KB PNGs. */
function espnLogo(path: string): string {
  return `https://a.espncdn.com/combiner/i?img=${path}&w=80&h=80`
}

/** College logos are keyed by team id; the pros' by abbreviation. */
/** An ESPN headshot (350×254 originals), resized for avatars. */
export function espnHeadshot(href: string | undefined): string | null {
  if (!href) return null
  const path = href.replace(/^https?:\/\/a\.espncdn\.com/, '')
  return `https://a.espncdn.com/combiner/i?img=${path}&w=128&h=93`
}

export function teamLogo(
  league: EspnLeague,
  abbreviation: string,
  teamId: string,
): string {
  // College teams' logos go by ESPN's school id, shared across sports.
  if (league === 'cfb' || league === 'cbb')
    return espnLogo(`/i/teamlogos/ncaa/500-dark/${teamId}.png`)
  return espnLogo(
    `/i/teamlogos/${league}/500-dark/${abbreviation.toLowerCase()}.png`,
  )
}

export function competitorTeam(
  league: EspnLeague,
  c: EspnCompetitor,
): SourceTeam {
  const abbreviation = c.team.abbreviation ?? c.team.id
  return {
    sourceId: c.team.id,
    name: c.team.displayName ?? c.team.name ?? c.team.id,
    abbreviation,
    logoUrl: teamLogo(league, abbreviation, c.team.id),
    // Basketball's conference ids aren't football's (its 8 is the Big 12),
    // so a college basketball team takes only its rank.
    ...(league === 'cfb'
      ? { rank: top25(c), conference: conferenceOf(c) }
      : league === 'cbb'
        ? { rank: top25(c) }
        : {}),
  }
}

/** ESPN's group ids for the major conferences. */
const CONFERENCE_IDS: Record<string, Conference> = {
  '8': 'sec',
  '5': 'big10',
  '4': 'big12',
  '1': 'acc',
}

/** A college team's major conference, or null for any other. */
export function conferenceOf(c: EspnCompetitor): Conference | null {
  const id = c.team.conferenceId ?? c.team.groups?.id
  return (id && CONFERENCE_IDS[id]) || null
}

/** A college team's AP Top 25 rank, or null when unranked. */
export function top25(c: EspnCompetitor): number | null {
  const rank = c.curatedRank?.current ?? c.rank
  return rank !== undefined && rank >= 1 && rank <= 25 ? rank : null
}

/** The numeric id at the end of an ESPN `$ref` path segment, e.g. `/athletes/8439`. */
export function refId(ref: string | undefined, kind: string): string | null {
  return ref?.match(new RegExp(`/${kind}/(\\d+)`))?.[1] ?? null
}

/**
 * ESPN's team schedule (`/teams/{id}/schedule`): scoreboard-like events,
 * but scores are objects and the status sits on the competition.
 */
export interface EspnTeamSchedule {
  events?: Array<{
    id: string
    date: string
    competitions?: Array<{
      status?: EspnStatus
      competitors?: Array<
        Omit<EspnCompetitor, 'score'> & {
          score?: string | { displayValue?: string; value?: number }
        }
      >
    }>
  }>
}

export function parseTeamSchedule(
  schedule: EspnTeamSchedule,
  league: EspnLeague,
): Array<ScheduledGame> {
  return parseScoreboard(
    {
      events: (schedule.events ?? []).map((e) => {
        const c = e.competitions?.[0]
        return {
          id: e.id,
          date: e.date,
          status: c?.status,
          competitions: [
            {
              competitors: (c?.competitors ?? []).map((t) => ({
                ...t,
                score:
                  typeof t.score === 'object' ? t.score.displayValue : t.score,
              })),
            },
          ],
        }
      }),
    },
    league,
  )
}

/** A Team's regular season and postseason from ESPN, merged. */
export async function fetchTeamSchedule(
  site: string,
  teamId: string,
  league: EspnLeague,
  getJson: <T>(url: string) => Promise<T>,
): Promise<Array<ScheduledGame>> {
  const seasons = await Promise.all(
    [2, 3].map((type) =>
      getJson<EspnTeamSchedule>(
        `${site}/teams/${encodeURIComponent(teamId)}/schedule?seasontype=${type}`,
      ).catch(() => ({ events: [] })),
    ),
  )
  const games = seasons.flatMap((s) => parseTeamSchedule(s, league))
  return [...new Map(games.map((g) => [g.sourceGameId, g])).values()]
}

/** ESPN's team list and each team's roster, a few at a time. */
export async function espnRosters<TRoster>(
  site: string,
  getJson: <T>(url: string) => Promise<T>,
): Promise<{
  teams: EspnTeams
  rosters: Array<{ teamId: string; roster: TRoster }>
}> {
  const teams = await getJson<EspnTeams>(`${site}/teams`)
  const ids = (teams.sports?.[0]?.leagues?.[0]?.teams ?? []).map(
    (t) => t.team.id,
  )
  const rosters = await mapPool(ids, ROSTER_CONCURRENCY, async (teamId) => ({
    teamId,
    roster: await getJson<TRoster>(`${site}/teams/${teamId}/roster`),
  }))
  return { teams, rosters }
}

export function parseScoreboard(
  scoreboard: EspnScoreboard,
  league: EspnLeague,
): Array<ScheduledGame> {
  return (scoreboard.events ?? []).flatMap((e) => {
    const competitors = e.competitions?.[0]?.competitors ?? []
    const a = competitors.find((c) => c.homeAway === 'away')
    const h = competitors.find((c) => c.homeAway === 'home')
    if (!a || !h) return []
    return [
      {
        league,
        sourceGameId: e.id,
        status: mapStatus(e.status),
        startsAt: e.date,
        sportsDay: sportsDayOf(new Date(e.date)),
        away: competitorTeam(league, a),
        home: competitorTeam(league, h),
        score: { away: Number(a.score ?? 0), home: Number(h.score ?? 0) },
      },
    ]
  })
}
