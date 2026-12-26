/**
 * What a Live Activity card shows: which of the Viewer's Games, in what
 * order, which is the large one, and the state sent to the phone
 * (docs/adr/0017). The app draws it as it comes. Pure.
 */

import { isCloseAndLate, segmentOf } from './facts'
import { fewerLegs } from './legs'
import { cut } from './words'
import type { CardGame, CardStakeIn } from './facts'
import type { CardStake, CardState, CardStateGame } from './schema'

const MINUTE = 60_000
/** A finished Game stays this long, then leaves. */
export const FINAL_STAYS_MS = 10 * MINUTE
/** A score is news, and orange, this long. */
export const SCORED_MS = MINUTE
/** A moment's Game stays large this long, unless another takes over. */
export const MOMENT_HOLDS_MS = 3 * MINUTE
/** Another Game takes over by outranking the large one by this much… */
const SWITCH_MARGIN = 15
/** …once it's been large this long. */
const LARGE_FOR_MS = 5 * MINUTE
export const MAX_GAMES = 4

/** A Game as its LiveCard keeps it. */
export interface KeptGame {
  game: CardGame
  stake: CardStakeIn
  /** Only ever goes up: an older one never replaces a newer. */
  rev: number
  /** When its LiveGame last said anything (ms). */
  heardAt: number
  finalAt: number | null
  scored: { side: 'away' | 'home'; at: number } | null
  /** When `game.text` last changed (ms). */
  textAt: number
}

export interface Large {
  id: string
  since: number
  /** A moment lit it: it stays until then. */
  holdUntil: number
}

export interface Moment {
  gameId: string
  line: string
  at: number
}

export const isOn = (k: KeptGame) =>
  k.game.status === 'live' || k.game.status === 'delayed'

function rank(stake: CardStakeIn): number {
  return stake.prediction
    ? 60
    : stake.starters > 0
      ? 50 + Math.min(8, stake.starters * 2)
      : 35
}

/** Its rank now: close and late counts for more. */
function rankNow(k: KeptGame): number {
  const bonus = k.stake.prediction || k.stake.starters > 0 ? 40 : 30
  return rank(k.stake) + (isCloseAndLate(k.game) ? bonus : 0)
}

/** The rows' order: it doesn't move for a clock or a score. */
function inOrder(kept: ReadonlyArray<KeptGame>): Array<KeptGame> {
  return [...kept].sort(
    (a, b) =>
      Number(isOn(b)) - Number(isOn(a)) ||
      rank(b.stake) - rank(a.stake) ||
      a.game.startsAt.localeCompare(b.game.startsAt) ||
      a.game.id.localeCompare(b.game.id),
  )
}

export const hasLeft = (k: KeptGame, now: number) =>
  k.finalAt !== null && now - k.finalAt >= FINAL_STAYS_MS

export function chooseLarge(
  current: Large | null,
  kept: ReadonlyArray<KeptGame>,
  now: number,
): Large | null {
  const rows = inOrder(kept)
  const held = rows.find((k) => k.game.id === current?.id)
  if (current && held && now < current.holdUntil) return current
  const on = rows.filter(isOn)
  const best = (on.length > 0 ? on : rows).reduce<KeptGame | null>(
    (a, k) => (!a || rankNow(k) > rankNow(a) ? k : a),
    null,
  )
  if (!best) return null
  const stays =
    current &&
    held &&
    (isOn(held) || on.length === 0) &&
    (now - current.since < LARGE_FOR_MS ||
      rankNow(best) < rankNow(held) + SWITCH_MARGIN)
  return stays ? current : { id: best.game.id, since: now, holdUntil: 0 }
}

function gameRow({ game: g }: KeptGame): CardStateGame {
  const over = g.status === 'final'
  const seg = segmentOf(g.league, g.label)
  const team = (t: CardGame['away']) => ({
    abbr: t.abbr,
    logo: t.logo,
    color: t.color,
    score: t.score,
  })
  return {
    id: g.id,
    league: g.league.toUpperCase(),
    state: over ? 'final' : g.status === 'delayed' ? 'delayed' : 'live',
    period: over ? null : seg.period,
    clock: g.status === 'live' ? seg.clock : null,
    away: team(g.away),
    home: team(g.home),
    winChance: g.status === 'live' ? (g.winChance ?? null) : null,
    url: `/?game=${encodeURIComponent(g.id)}&day=${g.sportsDay}`,
  }
}

function lineFor(
  k: KeptGame,
  moment: Moment | null,
  now: number,
): CardState['line'] {
  const scored =
    k.scored && now - k.scored.at < SCORED_MS ? k.scored.side : null
  // The moment's own words, until a later Play a minute on.
  const lit =
    moment?.gameId === k.game.id &&
    (now - moment.at < SCORED_MS || k.textAt <= moment.at)
  if (lit) return { text: cut(moment.line, 90), moment: true, scored }
  if (k.game.status !== 'live' || !k.game.text) return null
  return { text: cut(k.game.text, 90), moment: false, scored }
}

export interface View {
  state: CardState
  /** Scores, states, periods, which Games and where Legs stand: sent soon. */
  prompt: string
  /** Everything else but `at`: sent once a minute. */
  minor: string
  /** Each shown Game's state and score, by id. */
  scores: Record<string, string>
  /** Where each shown Leg stands. */
  legs: string
  /** A Game on it is still being played. */
  on: boolean
}

/** The state for these Games, or null with none to show. */
export function buildView(
  kept: ReadonlyArray<KeptGame>,
  large: Large | null,
  moment: Moment | null,
  stakes: ReadonlyArray<CardStake>,
  now: number,
): View | null {
  const rows = inOrder(kept)
  const first = rows.find((k) => k.game.id === large?.id) ?? rows.at(0)
  if (!first) return null
  const shown = [first, ...rows.filter((k) => k !== first)].slice(0, MAX_GAMES)
  const games = shown.map(gameRow)
  const state: CardState = {
    v: 1,
    at: Math.floor(first.heardAt / 1000),
    games,
    more: rows.filter((k) => isOn(k) && !shown.includes(k)).length,
    line: lineFor(first, moment, now),
    stakes: stakes.slice(0, 2),
  }
  const scores = Object.fromEntries(
    games.map((g) => [g.id, `${g.state} ${g.away.score}-${g.home.score}`]),
  )
  const legs = JSON.stringify(
    state.stakes.flatMap((s) => (s.legs ?? []).map((l) => l.state)),
  )
  return {
    state,
    legs,
    prompt: JSON.stringify([
      games.map((g) => [g.id, scores[g.id], g.period]),
      state.more,
      legs,
    ]),
    minor: JSON.stringify([
      games.map((g) => [g.clock, g.winChance]),
      state.line,
      state.stakes,
    ]),
    scores,
    on: shown.some(isOn),
  }
}

const bytes = (value: unknown) =>
  new TextEncoder().encode(JSON.stringify(value)).length

/** Apple takes 4,096 bytes; we stay under this for the whole push. */
export const MAX_PUSH_BYTES = 3_000

/**
 * The state, made to fit beside `rest` bytes of push. First to go are the
 * extras: Starters from the end, the other Games' win chances, Legs past
 * three. Then the second stake, the line's end and the other stake.
 */
export function fitState(state: CardState, rest: number): CardState {
  const room = MAX_PUSH_BYTES - rest
  const stakes = (
    s: CardState,
    change: (stake: CardStake) => CardStake,
  ): CardState => ({ ...s, stakes: s.stakes.map(change) })
  const steps: Array<(s: CardState) => CardState> = [
    ...[2, 1, 0].map(
      (max) => (s: CardState) =>
        stakes(s, (stake) =>
          stake.starters
            ? { ...stake, starters: stake.starters.slice(0, max) }
            : stake,
        ),
    ),
    (s) => ({
      ...s,
      // Left out, not null: that's no shorter.
      games: s.games.map((g, i) =>
        i === 0 ? g : { ...g, winChance: undefined },
      ),
    }),
    ...[4, 3].map(
      (max) => (s: CardState) =>
        stakes(s, (stake) => {
          if (!stake.legs || stake.legs.length <= max) return stake
          const legs = fewerLegs(stake.legs, max)
          const dropped = stake.legs.length - legs.length
          return { ...stake, legs, moreLegs: (stake.moreLegs ?? 0) + dropped }
        }),
    ),
    (s) => ({ ...s, stakes: s.stakes.slice(0, 1) }),
    (s) => ({
      ...s,
      line: s.line && { ...s.line, text: cut(s.line.text, 40) },
    }),
    (s) => ({ ...s, stakes: [] }),
    (s) => ({ ...s, line: null }),
  ]
  let out = state
  for (const step of steps) {
    if (bytes(out) <= room) break
    out = step(out)
  }
  return out
}
