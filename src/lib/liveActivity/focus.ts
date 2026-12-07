/**
 * Which one thing the Live Activity shows (docs/adr/0014). Hark allows one
 * card per phone, so in `auto` the owner's Stakes rank what's live: a Game
 * they hold a Prediction on or start Fantasy Players in, higher in Clutch;
 * then a followed Game (also higher in Clutch); then a Fantasy Matchup
 * while its Starters play. A pinned Game or Matchup shows whenever it's on.
 *
 * Focus changes only on a meaningful difference (hysteresis): the new
 * thing must outrank the current by SWITCH_MARGIN, and the current must
 * have held for MIN_DWELL_MS, unless it's gone. Pure.
 */

import type { Card } from './format'

export const FOCUS_MODES = ['auto', 'game', 'fantasy', 'off'] as const
export type FocusMode = (typeof FOCUS_MODES)[number]

/** `game:<gameId>` or `fantasy:<leagueRowId>`. */
export type FocusKey = string

export const gameKey = (gameId: string): FocusKey => `game:${gameId}`
export const fantasyKey = (leagueRowId: string): FocusKey =>
  `fantasy:${leagueRowId}`

export interface Candidate {
  key: FocusKey
  /** Higher matters more (see gameRank, fantasyRank). */
  rank: number
  card: Card
}

export interface FocusSettings {
  mode: FocusMode
  pinnedGameId: string | null
  pinnedLeagueRowId: string | null
}

export interface CurrentFocus {
  key: FocusKey
  since: number
  rank: number
}

/** A new focus must outrank the current by this much… */
export const SWITCH_MARGIN = 15
/** …and the current must have held this long. */
export const MIN_DWELL_MS = 5 * 60_000

export interface GameStakeFacts {
  prediction: boolean
  /** The owner's own Starters playing in it. */
  mineStarters: number
  /** Only the opponent's Starters. */
  opponentStarters: number
  following: boolean
  clutch: boolean
}

/**
 * A live Game's rank, or null when the owner has nothing on it (auto never
 * shows a Game they don't care about).
 */
export function gameRank(s: GameStakeFacts): number | null {
  const staked = s.prediction || s.mineStarters > 0
  let base: number
  if (s.prediction) base = 60
  else if (s.mineStarters > 0) base = 50 + Math.min(8, s.mineStarters * 2)
  else if (s.following) base = 35
  else if (s.opponentStarters > 0) base = 30
  else return null
  // Clutch lifts a staked Game above every other; a followed one above
  // calm staked Games.
  const clutch = s.clutch ? (staked ? 40 : 30) : 0
  return base + clutch
}

/** A Fantasy Matchup's rank while Starters play: under any followed Game. */
export function fantasyRank(inPlay: number): number {
  return 20 + Math.min(9, inPlay * 2)
}

/**
 * The focus now. `excluded` are things already ended (a Final shown): they
 * are never picked again.
 */
export function chooseFocus(
  current: CurrentFocus | null,
  candidates: ReadonlyArray<Candidate>,
  settings: FocusSettings,
  now: number,
  excluded: ReadonlySet<FocusKey> = new Set(),
): Candidate | null {
  const open = candidates.filter((c) => !excluded.has(c.key))
  switch (settings.mode) {
    case 'off':
      return null
    case 'game':
      return settings.pinnedGameId
        ? (open.find((c) => c.key === gameKey(settings.pinnedGameId!)) ?? null)
        : null
    case 'fantasy':
      return settings.pinnedLeagueRowId
        ? (open.find(
            (c) => c.key === fantasyKey(settings.pinnedLeagueRowId!),
          ) ?? null)
        : null
    case 'auto':
      break
  }
  const best = open.reduce<Candidate | null>(
    (a, c) => (!a || c.rank > a.rank ? c : a),
    null,
  )
  if (!current) return best
  const held = open.find((c) => c.key === current.key)
  if (!held) return best
  // An ending card is always seen through (its end is sent next).
  if (held.card.end) return held
  if (!best || best.key === held.key) return held
  const outranks = best.rank >= held.rank + SWITCH_MARGIN
  const dwelt = now - current.since >= MIN_DWELL_MS
  return outranks && dwelt ? best : held
}
