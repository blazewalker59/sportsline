/**
 * The best Lineup for one period, from the roster as it is: Quick lineup's
 * own choice, line for line the iPhone's (native/src/phone/lineup/best.rs),
 * so an Alert names who the sheet will put in. Both are held to the same
 * cases (native/tests/fixtures/lineup-best.json). Pure.
 *
 * In this order: the most starting places with someone who plays; the
 * fewest who are doubtful; the most points, projected or else averaged; the
 * fewest moves. Without points (a category league) whoever starts and plays
 * stays, and the most rostered come in. No one is added, dropped, or moved
 * to or from IR, and no one locked or whose Game has begun is touched.
 */

import type { FantasyLineup, LineupEntry, SlotMove } from './lineup'

/** Each outweighs everything under it, over a whole Lineup. */
const PLAYS = 1_000_000_000_000n
const NOT_DOUBTFUL = 10_000_000_000n
const STAYS = 100_000_000n
/** For each hundredth of a point. */
const POINT = 100n
const MOVE = 1n
const NEVER = 1_000_000_000_000_000n

/**
 * ESPN's statuses for someone who won't play: out, suspended, on injured
 * reserve or an injured list, or on baseball's leave lists. Doubtful,
 * questionable and day-to-day may all play.
 */
const OUT =
  /^(?:OUT|SUSPENSION|INJURY_RESERVE|PATERNITY|BEREAVEMENT|\w+_[DI]L)$/

export const isOut = (injury: string | null | undefined): boolean =>
  OUT.test(injury ?? '')

export const plays = (p: LineupEntry) =>
  !isOut(p.injury) && p.games?.length !== 0

/** One of their Games in the period has started. */
export const hasBegun = (p: LineupEntry, now: number) =>
  p.games?.some((g) => !g.tbd && g.startsAt <= now) ?? false

/**
 * Who changes place, those coming in first; null when the schedule
 * couldn't be read. `owned`: how many leagues have each Player, in percent.
 */
export function bestLineup(
  lineup: FantasyLineup,
  owned: ReadonlyMap<number, number>,
  now: number,
): Array<SlotMove> | null {
  const rows = lineup.rows.filter((r) => r.kind !== 'ir')
  if (rows.some((r) => r.player && r.player.games === null)) return null
  const free = (p: LineupEntry) => !p.lock.locked && !hasBegun(p, now)
  const men = rows.flatMap((r) =>
    r.player && free(r.player)
      ? [{ p: r.player, from: r.slotId, kind: r.kind }]
      : [],
  )
  const places = rows
    .filter((r) => r.kind === 'starter' && (!r.player || free(r.player)))
    .map((r) => r.slotId)
  const bench = lineup.slots.find((s) => s.kind === 'bench')?.slotId
  if (bench === undefined) return null
  if (!lineup.editable || men.length === 0) return []
  const projected = men.some((m) => m.p.projected !== null)
  const averaged = men.some((m) => m.p.average !== null)
  const points = (p: LineupEntry) => {
    const x = projected
      ? p.projected
      : averaged
        ? p.average
        : (owned.get(p.espnId) ?? null)
    const clamped = Math.min(Math.max(x ?? 0, 0), 1000)
    return BigInt(Math.round(clamped * 100)) * POINT
  }
  const goes = (p: LineupEntry, to: number) =>
    p.moves.some(
      (w) => w.slotId === to && w.landsOn.period === lineup.period.period,
    )
  // A place on the bench for each of them, after the starting ones.
  const cost = men.map(({ p, from, kind }) => {
    const start = places.map((to) => {
      const stays = from === to
      // No one who doesn't play is put in, or passed from place to place.
      if (!plays(p)) return stays ? 0n : NEVER
      if (!stays && !goes(p, to)) return NEVER
      const sure = p.injury === 'DOUBTFUL' ? 0n : NOT_DOUBTFUL
      const keep = !projected && !averaged && kind === 'starter' ? STAYS : 0n
      return (stays ? 0n : MOVE) - PLAYS - sure - keep - points(p)
    })
    const sit = kind === 'bench' ? 0n : goes(p, bench) ? MOVE : NEVER
    return [...start, ...men.map(() => sit)]
  })
  return assign(cost)
    .flatMap((at, i) => {
      const { p, from, kind } = men[i]
      const to = places.at(at) ?? bench
      if (to === from) return []
      const order = kind === 'bench' ? 0 : at < places.length ? 1 : 2
      return [{ order, move: { espnId: p.espnId, toSlotId: to } }]
    })
    .sort((a, b) => a.order - b.order)
    .map((s) => s.move)
}

/**
 * The column for each row that costs the least in all (the Hungarian
 * method). At least as many columns as rows.
 */
function assign(cost: ReadonlyArray<ReadonlyArray<bigint>>): Array<number> {
  const n = cost.length
  const m = cost[0].length
  const u = Array<bigint>(n + 1).fill(0n)
  const v = Array<bigint>(m + 1).fill(0n)
  // Which row each column has, both from 1; 0 is none.
  const has = Array<number>(m + 1).fill(0)
  for (let i = 1; i <= n; i++) {
    has[0] = i
    let at = 0
    const least = Array<bigint | null>(m + 1).fill(null)
    const from = Array<number>(m + 1).fill(0)
    const used = Array<boolean>(m + 1).fill(false)
    while (has[at] !== 0) {
      used[at] = true
      const row = has[at]
      let delta: bigint | null = null
      let next = 0
      for (let j = 1; j <= m; j++) {
        if (used[j]) continue
        const c = cost[row - 1][j - 1] - u[row] - v[j]
        const was = least[j]
        if (was === null || c < was) {
          least[j] = c
          from[j] = at
        }
        const now = least[j]!
        if (delta === null || now < delta) {
          delta = now
          next = j
        }
      }
      const by = delta ?? 0n
      for (let j = 0; j <= m; j++) {
        if (used[j]) {
          u[has[j]] += by
          v[j] -= by
        } else if (j > 0) {
          const l = least[j]
          if (l !== null) least[j] = l - by
        }
      }
      at = next
    }
    while (at !== 0) {
      has[at] = has[from[at]]
      at = from[at]
    }
  }
  const out = Array<number>(n).fill(0)
  for (let j = 1; j <= m; j++) if (has[j] !== 0) out[has[j] - 1] = j - 1
  return out
}
