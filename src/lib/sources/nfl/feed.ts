/**
 * The slice of ESPN's NFL responses the adapter reads: the site API summary
 * (`/apis/site/v2/sports/football/nfl/summary?event=`) for status, drives
 * and box score, and the core API plays list for each Play's participants.
 * Loose on purpose; every field is treated as possibly absent.
 */

import type { EspnSummaryHeader, EspnWinProbability } from '../espn/common'

interface Ref {
  $ref?: string
}

/**
 * A drive's play: the core API's play. Its participants come inline (an
 * athlete's id and name, not a $ref), and only on the latest play.
 */
export interface EspnDrivePlay extends NflCorePlay {
  wallclock?: string
}

interface EspnDrive {
  id: string
  description?: string
  displayResult?: string
  team?: { id?: string; abbreviation?: string }
  plays?: Array<EspnDrivePlay>
}

interface EspnBoxStatistics {
  name: string
  labels?: Array<string>
  athletes?: Array<{
    athlete: { id: string; displayName?: string }
    stats?: Array<string>
  }>
}

export interface NflSummary {
  header: EspnSummaryHeader
  winprobability?: EspnWinProbability
  drives?: { previous?: Array<EspnDrive>; current?: EspnDrive }
  boxscore?: {
    players?: Array<{
      team: { id: string; abbreviation?: string }
      statistics?: Array<EspnBoxStatistics>
    }>
    /** Each team's totals (`totalYards`, `thirdDownEff`…). */
    teams?: Array<{
      team: { id: string }
      statistics?: Array<{ name: string; displayValue?: string }>
    }>
  }
}

interface NflDownDistance {
  down?: number
  distance?: number
  downDistanceText?: string
  team?: Ref & { id?: string }
}

export interface NflCorePlay {
  id: string
  sequenceNumber?: string
  type?: { id?: string; text?: string }
  text?: string
  awayScore?: number
  homeScore?: number
  period?: { number?: number }
  clock?: { displayValue?: string }
  scoringPlay?: boolean
  isTurnover?: boolean
  isPenalty?: boolean
  statYardage?: number
  modified?: string
  team?: Ref & { id?: string }
  start?: NflDownDistance
  end?: NflDownDistance
  participants?: Array<{
    athlete?: Ref & { id?: string; displayName?: string }
    type?: string
    order?: number
  }>
}

export interface NflCorePlays {
  items?: Array<NflCorePlay>
}

export interface NflRoster {
  athletes?: Array<{
    items?: Array<{
      id: string
      fullName?: string
      displayName?: string
      position?: { abbreviation?: string }
      headshot?: { href?: string }
    }>
  }>
}
