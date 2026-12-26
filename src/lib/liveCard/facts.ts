/**
 * A Game as a Live Activity card needs it, read from what a LiveGame knows
 * after a poll: its period and clock, its teams' logos and colours, and
 * whether it's close and late. Pure.
 */

import { cut } from './words'
import type { League } from '@/lib/model/types'
import type { TeamRef } from '@/lib/model/timeline'
import { teamColors } from '@/lib/brand/teamColors'

export interface CardTeam {
  id: string
  abbr: string
  logo: string | null
  color: string | null
  score: number
}

/** One Game's facts, whole each time: a later one replaces an earlier. */
export interface CardGame {
  id: string
  league: League
  status: 'live' | 'delayed' | 'final' | 'postponed'
  startsAt: string
  sportsDay: string
  /** The Source's label: "Q4 1:42", "2nd 05:40", "Top 7th", "Halftime". */
  label: string | null
  away: CardTeam
  home: CardTeam
  /** The home Team's chance to win, 0–100. */
  winChance?: number | null
  /** The latest Play, in words. */
  text: string | null
}

/** Why a Game is the Viewer's: what ranks it. */
export interface CardStakeIn {
  prediction: boolean
  /** Their own Starters in it. */
  starters: number
  followed: boolean
}

const REGULATION: Record<League, number> = {
  nfl: 4,
  cfb: 4,
  nba: 4,
  cbb: 2,
  nhl: 3,
  mlb: 9,
}

interface Segment {
  /** 1-based; overtimes follow regulation. 0: unknown. */
  number: number
  period: string | null
  clock: string | null
  /** Between periods: nothing is being played. */
  between: boolean
}

export function segmentOf(league: League, label: string | null): Segment {
  const none = { number: 0, period: null, clock: null, between: false }
  const text = (label ?? '').trim()
  if (!text) return none
  if (/^half(time)?$/i.test(text))
    return {
      number: REGULATION[league] / 2,
      period: 'Half',
      clock: null,
      between: true,
    }
  if (league === 'mlb') {
    const m = /^(top|bot|bottom|mid|middle|end)\s+(\d+)/i.exec(text)
    if (!m) return { ...none, period: cut(text, 8) }
    const half = m[1].toLowerCase().slice(0, 3)
    return {
      number: Number(m[2]),
      period: `${half[0].toUpperCase()}${half.slice(1)} ${m[2]}`,
      clock: null,
      between: half === 'mid' || half === 'end',
    }
  }
  const ended = /^end of /i.test(text)
  const [token, time] = text.replace(/^end of /i, '').split(/\s+/)
  const regulation = REGULATION[league]
  const ordinal = /^(\d)(?:st|nd|rd|th)$/i.exec(token)
  const plain = /^[QHP](\d)$/i.exec(token)
  const overtime = /^(\d*)OT$/i.exec(token)
  const number = ordinal
    ? Number(ordinal[1])
    : plain
      ? Number(plain[1])
      : overtime
        ? regulation + (Number(overtime[1]) || 1)
        : 0
  // Hockey's Source says "2nd".
  const name = ordinal ? `P${ordinal[1]}` : token.toUpperCase()
  const clock =
    !ended && time && /^(?:\d{1,2}:\d{2}|\d{1,2}(?:\.\d)?)$/.test(time)
      ? time.replace(/^0(?=\d:)/, '')
      : null
  return {
    number,
    period: cut(ended ? `End ${name}` : name, 8),
    clock,
    between: ended,
  }
}

function seconds(clock: string | null): number {
  if (!clock) return Infinity
  const [a, b] = clock.split(':')
  return b === undefined ? Number(a) : Number(a) * 60 + Number(b)
}

/**
 * Close and late: the last five minutes of regulation or overtime, within
 * a score (8 in football, 5 in basketball, a goal in hockey), or baseball's
 * 9th on within three runs.
 */
export function isCloseAndLate(g: CardGame): boolean {
  if (g.status !== 'live') return false
  const seg = segmentOf(g.league, g.label)
  const margin = Math.abs(g.away.score - g.home.score)
  if (g.league === 'mlb') return seg.number >= 9 && margin <= 3
  const last = REGULATION[g.league]
  const late =
    seg.number > last ||
    (seg.number === last && !seg.between && seconds(seg.clock) <= 300)
  const near = { nhl: 1, nba: 5, cbb: 5, nfl: 8, cfb: 8 }[g.league]
  return late && margin <= near
}

/** ESPN's file name where it isn't the club's abbreviation, lower case. */
const ESPN_FILE: Partial<Record<League, Record<string, string>>> = {
  mlb: { AZ: 'ari', CWS: 'chw' },
  nhl: { NJD: 'nj', TBL: 'tb', UTA: 'utah', SJS: 'sj', LAK: 'la' },
}

/**
 * The app carries these four Leagues' logos under ESPN's names. The NFL's
 * and NBA's addresses are ESPN's; baseball's and hockey's aren't.
 */
export function cardLogo(
  league: League,
  team: Pick<TeamRef, 'abbreviation' | 'logoUrl'>,
): string | null {
  if (league === 'mlb' || league === 'nhl') {
    const file =
      ESPN_FILE[league]![team.abbreviation] ?? team.abbreviation.toLowerCase()
    return /^[a-z]{2,4}$/.test(file) ? `${league}/${file}` : null
  }
  if (league !== 'nfl' && league !== 'nba') return null
  const m = /\/teamlogos\/(nfl|nba)\/[^/]+\/([a-z0-9]+)\.png/.exec(
    team.logoUrl ?? '',
  )
  return m ? `${m[1]}/${m[2]}` : null
}

export function cardTeam(
  league: League,
  team: TeamRef & { name: string },
  score: number,
): CardTeam {
  const color = teamColors(league, team.name)?.primary
  return {
    id: team.id,
    abbr: team.abbreviation.slice(0, 5),
    logo: cardLogo(league, team),
    color: color && /^#[0-9a-f]{6}$/i.test(color) ? color.toUpperCase() : null,
    score,
  }
}
