/**
 * What a Leg still needs, from its Game as it stands: the arithmetic behind
 * the Outlook's "6 more" and "181 left". Pure.
 *
 * Kalshi's lines are whole-number thresholds: `target` is the count that
 * wins a yes (30 for 30+), so a no wins at `target - 1` or fewer. There's
 * no pushing on one; a market that settled in between is over, neither way.
 */

import type { PredictionView } from '@/lib/kalshi/read'
import type { GameSummary } from '@/lib/model/timeline'
import type { GameBox } from '@/lib/model/types'
import { legState } from '@/lib/kalshi/legState'
import { marginText, progressShare, statOf } from '@/lib/kalshi/props'
import { played, teamName } from '@/lib/liveCard/legs'
import { isLiveGame } from '@/lib/timeline/stakes'

export type OutlookLeg = PredictionView['legs'][number]

export type LegStanding =
  | {
      state: 'open'
      figure: string | null
      detail: string | null
      /** How far along a yes on a count is, 0 to 1. */
      share: number | null
    }
  /** It has what it needs: nothing left to ask for. */
  | { state: 'hit' }
  /** It can't be won now, so neither can its Combo. */
  | { state: 'dead' }
  /**
   * Nothing to ask for, and not certainly either: settled in between,
   * waiting on Kalshi, or past a line it could still come back over.
   */
  | { state: 'out' }

const HIT = { state: 'hit' } as const
const DEAD = { state: 'dead' } as const
const OUT = { state: 'out' } as const

export const percentText = (chance: number | null): string | null =>
  chance === null
    ? null
    : `${Math.min(100, Math.max(0, Math.round(chance * 100)))}%`

/** A market on who wins the whole Game. */
const isWinner = (leg: OutlookLeg) =>
  /GAME$/.test((leg.eventTicker ?? '').split('-')[0])

const statFor = (leg: OutlookLeg) =>
  leg.game && leg.eventTicker ? statOf(leg.game.league, leg.eventTicker) : null

/** Yards can be lost again; every other count only goes up. */
const canFall = (label: string) => label.includes('yds')

/**
 * Has this Player left a baseball Game for good? Nobody comes back in: a
 * pitcher is done once another follows him, a batter once the next row is
 * his substitute (the box lists both in order).
 */
function leftForGood(
  game: GameSummary,
  box: GameBox,
  playerId: string,
  table: string | undefined,
): boolean {
  if (game.league !== 'mlb' || !table) return false
  return box.tables.some((t) => {
    if (!t.title.endsWith(` ${table}`)) return false
    const at = t.rows.findIndex((r) => r.player.id === playerId)
    if (at < 0 || at + 1 >= t.rows.length) return false
    return table === 'Pitching' || t.rows[at + 1].sub
  })
}

/** How far the Leg's Team leads by (negative behind); null without one. */
function leadOf(leg: OutlookLeg): number | null {
  const g = leg.game
  if (!g) return null
  const { away, home } = g.score
  if (leg.teamId === g.homeTeam.id) return home - away
  if (leg.teamId === g.awayTeam.id) return away - home
  return null
}

export function legStanding(
  leg: OutlookLeg,
  /** Its Game's box score, when it was read. */
  box: GameBox | null,
): LegStanding {
  const settled =
    leg.settled ??
    legState(
      'yes',
      leg.status === 'pending' ? null : leg.status === 'won' ? 'yes' : 'no',
    )
  if (settled === 'won') return HIT
  if (settled === 'lost') return DEAD
  if (settled === 'between') return OUT

  const unknown = {
    state: 'open',
    figure: null,
    detail: percentText(leg.chance),
    share: null,
  } as const
  const { game } = leg
  if (!game || game.status === 'scheduled') return unknown
  if (game.status === 'postponed') return OUT
  const final = game.status === 'final'
  if (!final && !isLiveGame(game)) return OUT
  const yes = leg.side === 'yes'

  if (isWinner(leg)) {
    const lead = leadOf(leg)
    if (lead === null) return final ? OUT : unknown
    const mine = yes ? lead : -lead
    if (final) return mine > 0 ? HIT : mine < 0 ? DEAD : OUT
    return {
      state: 'open',
      figure: marginText(mine),
      detail: null,
      share: null,
    }
  }

  const stat = statFor(leg)
  const p = leg.progress
  // A count needs its box score: without one its 0 is only a guess.
  if (!stat || !p || (!stat.score && !box)) return final ? OUT : unknown
  const count = Math.trunc(p.current)
  const short = p.target - count

  if (stat.score === 'margin') {
    // `short` is what a yes still needs; a no holds while it's above 0.
    const covers = yes ? short <= 0 : short > 0
    if (final) return covers ? HIT : DEAD
    const mine = marginText(yes ? count : -count)
    if (!covers)
      return {
        state: 'open',
        figure: `${yes ? short : 1 - short} more`,
        detail: mine,
        share: null,
      }
    return {
      state: 'open',
      figure: mine,
      detail: `${yes ? -short : short - 1} to spare`,
      share: null,
    }
  }

  const gone =
    !stat.score &&
    !stat.team &&
    leg.playerId !== null &&
    box !== null &&
    (final
      ? played(game.league, box, leg.playerId, stat.table)
      : leftForGood(game, box, leg.playerId, stat.table))
  // A Final a Player never played in is Kalshi's to settle.
  if (final && !stat.score && !stat.team && !gone) return OUT
  const over = final || gone
  if (short <= 0) {
    if (yes) return HIT
    return over || !canFall(p.label) ? DEAD : OUT
  }
  if (over) return yes ? DEAD : HIT
  return yes
    ? {
        state: 'open',
        figure: `${short} more`,
        detail: `${count} of ${p.target} ${p.label}`,
        share: progressShare(p),
      }
    : {
        state: 'open',
        figure: `${short - 1} left`,
        detail: leg.playerId ? `${count} ${p.label} so far` : `${count} so far`,
        share: null,
      }
}

// ─── What a Leg is called ─────────────────────────────────────────────────

const sameCity = (a: string, b: string) => {
  const plain = (s: string) => s.replace(/^LA$/, 'Los Angeles')
  return plain(a) === plain(b)
}

/** "New York", or the nickname where that wouldn't say which. */
function placeOf(game: GameSummary, side: 'away' | 'home'): string {
  const team = side === 'home' ? game.homeTeam : game.awayTeam
  const other = side === 'home' ? game.awayTeam : game.homeTeam
  const nick = teamName(game.league, team)
  const city = (t: typeof team) => {
    const last = teamName(game.league, t)
    return t.name.endsWith(last) ? t.name.slice(0, -last.length).trim() : ''
  }
  // A college goes by its abbreviation, as everywhere else.
  if (game.league === 'cfb' || game.league === 'cbb') return nick
  const own = city(team)
  return own === '' || sameCity(own, city(other)) ? nick : own
}

/** The line as it's written: a target of 225 is 224.5. */
const lineOf = (target: number) => target - 0.5

/**
 * The Leg in a few words, from the Viewer's side: "Brunson 30+ pts", "New
 * York win", "Boston +3.5", "Under 224.5". `who` is the Player's short
 * name. What can't be worded this way keeps Kalshi's title.
 */
export function legTitle(leg: OutlookLeg, who: string | null): string {
  const raw = `${leg.side === 'no' ? 'Not: ' : ''}${leg.title}`
  const { game } = leg
  if (!game) return raw
  const yes = leg.side === 'yes'
  const side =
    leg.teamId === game.homeTeam.id
      ? 'home'
      : leg.teamId === game.awayTeam.id
        ? 'away'
        : null
  const other = side === 'home' ? 'away' : 'home'
  if (isWinner(leg))
    return side ? `${placeOf(game, yes ? side : other)} win` : raw
  const stat = statFor(leg)
  const target = leg.progress?.target
  if (!stat || target === undefined) return raw
  const line = lineOf(target)
  if (stat.score === 'total') return `${yes ? 'Over' : 'Under'} ${line}`
  if (stat.score === 'margin') {
    if (!side) return raw
    return yes
      ? `${placeOf(game, side)} −${line}`
      : `${placeOf(game, other)} +${line}`
  }
  const subject = leg.playerId ? who : side && placeOf(game, side)
  if (!subject) return raw
  return yes
    ? `${subject} ${target}+ ${stat.label}`
    : `${subject} under ${line} ${stat.label}`
}

/** The stat a Player's Leg counts ("pts"), when it's one we follow. */
export const legStat = (leg: OutlookLeg): string | null =>
  statFor(leg)?.label ?? null
