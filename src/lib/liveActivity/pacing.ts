/**
 * How often a Live Activity may talk to Hark (docs/adr/0014). Hark allows
 * 300 requests a minute per service, shared with every other notification
 * the owner's service sends; iOS budgets push-to-starts, so fresh starts
 * are a minute apart at least. Changes are coalesced: a burst of plays
 * becomes one update carrying the latest card. Pure.
 */

import type { League } from '@/lib/model/types'

const SECOND = 1000
const MINUTE = 60 * SECOND

/** Never start (push-to-start, which alerts) more often than this. */
export const MIN_START_GAP_MS = MINUTE
/** After a Final's end, the next thing waits this long to take the slot. */
export const AFTER_END_HOLD_MS = 3 * MINUTE
/** A score, a period, a Play: at most this often… */
export const MAJOR_GAP_MS = 10 * SECOND
/** …except in basketball, where baskets come every few possessions. */
export const BASKETBALL_MAJOR_GAP_MS = 30 * SECOND
/** The clock, odds, Fantasy points: at most this often. */
export const MINOR_GAP_MS = 3 * MINUTE
/** Our own cap per rolling minute, well under Hark's 300. */
export const MAX_PER_MINUTE = 20
/** Restart an activity this long before Hark's eight-hour expiry. */
export const RENEW_BEFORE_EXPIRY_MS = 10 * MINUTE
/** With nothing to show, an activity lingers this long before it ends. */
export const IDLE_END_MS = 5 * MINUTE

export function majorGap(league: League | null): number {
  return league === 'nba' || league === 'cbb'
    ? BASKETBALL_MAJOR_GAP_MS
    : MAJOR_GAP_MS
}

/** Wait after the n-th failure in a row (n ≥ 1): 15s doubling to 10 min. */
export function failureBackoff(failures: number): number {
  return Math.min(10 * MINUTE, 15 * SECOND * 2 ** Math.max(0, failures - 1))
}

/**
 * When a change may go: `major` after the major gap since the last send,
 * otherwise after the minor gap. Earlier than `now` means now.
 */
export function sendAfter(
  lastSentAt: number,
  kind: 'major' | 'minor',
  league: League | null,
): number {
  return lastSentAt + (kind === 'major' ? majorGap(league) : MINOR_GAP_MS)
}

/** Requests in the last minute, and when the window has room again. */
export function windowRoom(
  sent: ReadonlyArray<number>,
  now: number,
): { recent: Array<number>; openAt: number } {
  const recent = sent.filter((t) => now - t < MINUTE)
  const openAt =
    recent.length < MAX_PER_MINUTE ? now : Math.min(...recent) + MINUTE
  return { recent, openAt }
}

/**
 * Right after a push-to-start the iPhone hasn't registered the activity's
 * update token yet: Hark stores an update sent then but delivers it to no
 * device (`accepted: 0`). The first update or end waits this long.
 */
export const FIRST_UPDATE_DELAY_MS = 20 * SECOND
/** An update Hark couldn't deliver is retried: 10s doubling to 2 min. */
export function undeliveredBackoff(attempts: number): number {
  return Math.min(2 * MINUTE, 10 * SECOND * 2 ** Math.max(0, attempts - 1))
}
/**
 * Updates undelivered this long: iOS dropped the start (Hark's
 * MissingUpdateToken), so start again.
 */
export const DROPPED_AFTER_MS = 150 * SECOND
/** Restarts for a dropped start before waiting DROPPED_WAIT_MS. */
export const MAX_DROP_RESTARTS = 2
export const DROPPED_WAIT_MS = 15 * MINUTE
/** An end Hark couldn't deliver is tried this many times in all. */
export const END_ATTEMPTS = 4
