/**
 * How often a LiveGame polls its Source (docs/adr/0001: ~5–10s behind the
 * Source while live). Pure.
 */

import type { GameStatus, Pause } from '@/lib/model/types'

const MIN_LIVE_SECONDS = 5
const MAX_LIVE_SECONDS = 15
const WAITING_SECONDS = 60
/**
 * Polls during a break in play (GameSnapshot.pause). A Durable Object is
 * billed for the time each poll runs, and halftime or an intermission is
 * 15–20 minutes of polls that find nothing; a short break (between
 * quarters or half-innings) is a couple of minutes.
 */
export const PAUSE_SECONDS: Record<Pause, number> = { long: 60, short: 20 }
/** Pre-game, a LiveGame wakes this long before first pitch/puck/tip. */
export const WARMUP_MINUTES = 15

/** A Game still live this long after it started has been lost track of. */
export const STUCK_AFTER_MS = 12 * 3_600_000

/** Milliseconds until the next poll, or null to stop polling. */
export function nextPollDelay(
  status: GameStatus,
  startsAt: string,
  now: Date,
  hintSeconds?: number,
  pause?: Pause,
): number | null {
  switch (status) {
    case 'final':
    case 'postponed':
      return null
    case 'delayed':
      return WAITING_SECONDS * 1000
    case 'live': {
      if (pause) return PAUSE_SECONDS[pause] * 1000
      const s = Math.min(
        MAX_LIVE_SECONDS,
        Math.max(MIN_LIVE_SECONDS, hintSeconds ?? MIN_LIVE_SECONDS),
      )
      return s * 1000
    }
    case 'scheduled': {
      const untilWarmup =
        Date.parse(startsAt) - WARMUP_MINUTES * 60_000 - now.getTime()
      // Too early: stop, and let the schedule cron wake the Game later.
      return untilWarmup > 0 ? null : WAITING_SECONDS * 1000
    }
  }
}

const RETRY_SECONDS = 30
const RATE_LIMITED_RETRY_SECONDS = 60
/** A Source's rate limit clears itself; only one that lasts this long is reported. */
export const RATE_LIMIT_GRACE_MS = 15 * 60_000

/** Did a Source answer 429 (Too Many Requests)? */
export function isRateLimited(error: unknown): boolean {
  return /\b429\b/.test(String(error))
}

/**
 * Did a Source refuse us (403)? ESPN turns Workers away in bursts of a few
 * minutes and then answers again, so a refusal is a blip until it lasts.
 */
export function isRefused(error: unknown): boolean {
  return /\b403 for /.test(String(error))
}

/**
 * A failure the next try usually gets past: a timeout, a Source's 5xx, or
 * Cloudflare resetting a Durable Object or dropping its connection (their
 * errors say `retryable`).
 */
export function isTransient(error: unknown): boolean {
  if (
    typeof error === 'object' &&
    error !== null &&
    (error as { retryable?: unknown }).retryable === true
  )
    return true
  return /timed out after|\b5\d\d for |network connection lost|internal error|object to be reset/i.test(
    String(error),
  )
}

/** Failed polls in a row before a transient failure is reported. */
export const TRANSIENT_REPORT_AFTER = 3

/**
 * After a failed poll: when to try again, and whether the failure is worth
 * reporting. `rateLimitedSince` is when the current run of 429s began, or
 * null when this failure isn't one.
 */
export function retryAfterFailure(
  rateLimitedSince: number | null,
  now: number,
): { delayMs: number; report: boolean } {
  if (rateLimitedSince === null) {
    return { delayMs: RETRY_SECONDS * 1000, report: true }
  }
  return {
    delayMs: RATE_LIMITED_RETRY_SECONDS * 1000,
    report: now - rateLimitedSince >= RATE_LIMIT_GRACE_MS,
  }
}

const SCHEDULE_INTERVAL_MS = 60_000

/** The Scheduler's next run: the next whole minute after `now`, epoch ms. */
export function nextMinute(now: number): number {
  return (Math.floor(now / SCHEDULE_INTERVAL_MS) + 1) * SCHEDULE_INTERVAL_MS
}
