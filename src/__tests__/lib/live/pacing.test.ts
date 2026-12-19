import { describe, expect, it } from 'vitest'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/vitest'
import type { GameStatus, Pause } from '@/lib/model/types'
import {
  isRateLimited,
  isRefused,
  isTransient,
  nextPollDelay,
  retryAfterFailure,
} from '@/lib/live/pacing'

const now = new Date('2026-10-01T23:00:00Z')

describe('nextPollDelay', () => {
  it('polls live Games at the Source hint, clamped to 5–15s', () => {
    expect(nextPollDelay('live', '', now, 10)).toBe(10_000)
    expect(nextPollDelay('live', '', now, 1)).toBe(5_000)
    expect(nextPollDelay('live', '', now, 60)).toBe(15_000)
    expect(nextPollDelay('live', '', now)).toBe(5_000)
  })

  it('polls slowly through a break in play, whatever the Source hint', () => {
    expect(nextPollDelay('live', '', now, 10, 'long')).toBe(60_000)
    expect(nextPollDelay('live', '', now, undefined, 'short')).toBe(20_000)
    expect(nextPollDelay('live', '', now, 5, undefined)).toBe(5_000)
  })

  it('stops a finished Game even if a break was reported', () => {
    expect(nextPollDelay('final', '', now, undefined, 'long')).toBeNull()
  })

  it('stops for finished or postponed Games', () => {
    expect(nextPollDelay('final', '', now)).toBeNull()
    expect(nextPollDelay('postponed', '', now)).toBeNull()
  })

  it('waits a minute at a time during a delay or the pre-game warmup', () => {
    expect(nextPollDelay('delayed', '', now)).toBe(60_000)
    expect(nextPollDelay('scheduled', '2026-10-01T23:10:00Z', now)).toBe(60_000)
  })

  it('stops for Games that are not close to starting', () => {
    expect(nextPollDelay('scheduled', '2026-10-02T02:00:00Z', now)).toBeNull()
  })
})

describe('nextPollDelay, for any Game', () => {
  propTest(
    'stops only when nothing is coming, and otherwise waits 5s to a minute',
    property(
      gen.constantFrom<GameStatus>(
        'scheduled',
        'live',
        'delayed',
        'final',
        'postponed',
      ),
      gen.int({ min: -30, max: 30 }),
      gen.option(gen.int({ min: -5, max: 120 })),
      gen.option(gen.constantFrom<Pause>('long', 'short')),
      (status, startsInMinutes, hint, pause, cx) => {
        const startsAt = new Date(
          now.getTime() + startsInMinutes * 60_000,
        ).toISOString()
        const delay = nextPollDelay(
          status,
          startsAt,
          now,
          hint ?? undefined,
          pause ?? undefined,
        )
        cx.collect(delay === null ? `${status}: stop` : `${status}: poll`)
        const stops =
          status === 'final' ||
          status === 'postponed' ||
          (status === 'scheduled' && startsInMinutes > 15)
        expect(delay === null, 'stops only when nothing is coming').toBe(stops)
        if (delay !== null) {
          expect(delay, 'at least 5s').toBeGreaterThanOrEqual(5_000)
          expect(delay, 'at most a minute').toBeLessThanOrEqual(60_000)
        }
        if (status === 'live' && !pause)
          expect(delay, 'live play polls within 5–15s').toBeLessThanOrEqual(
            15_000,
          )
      },
    ),
  )
})

describe('retryAfterFailure', () => {
  propTest(
    'retries within a minute, and once a rate limit is reported it stays reported',
    property(
      gen.option(gen.int({ min: 0, max: 30 })),
      gen.int({ min: 0, max: 30 }),
      gen.int({ min: 0, max: 10 }),
      (since, at, later, cx) => {
        const t0 = Date.parse('2026-10-06T23:00:00Z')
        const sinceMs = since === null ? null : t0 + since * 60_000
        const t = Math.max(sinceMs ?? t0, t0 + at * 60_000)
        const first = retryAfterFailure(sinceMs, t)
        const next = retryAfterFailure(sinceMs, t + later * 60_000)
        cx.collect(
          sinceMs === null ? 'other' : first.report ? 'reported' : 'grace',
        )
        expect(
          first.delayMs,
          'retries in 30s to a minute',
        ).toBeGreaterThanOrEqual(30_000)
        expect(first.delayMs, 'retries in 30s to a minute').toBeLessThanOrEqual(
          60_000,
        )
        expect(next.delayMs, 'same delay while the cause is the same').toBe(
          first.delayMs,
        )
        if (first.report) expect(next.report, 'stays reported').toBe(true)
      },
    ),
  )

  const t = Date.parse('2026-10-06T23:00:00Z')

  it('retries other failures in 30s and reports them', () => {
    expect(retryAfterFailure(null, t)).toEqual({
      delayMs: 30_000,
      report: true,
    })
  })

  it('waits out a rate limit a minute at a time, reporting only once it lasts 15 minutes', () => {
    expect(retryAfterFailure(t, t)).toEqual({ delayMs: 60_000, report: false })
    expect(retryAfterFailure(t, t + 14 * 60_000).report).toBe(false)
    expect(retryAfterFailure(t, t + 15 * 60_000).report).toBe(true)
  })
})

describe('isRefused', () => {
  it("spots a Source's 403, not a 403 elsewhere in a URL", () => {
    expect(isRefused(new Error('ESPN 403 for https://x/1'))).toBe(true)
    expect(isRefused(new Error('ESPN 500 for https://x/403'))).toBe(false)
  })
})

describe('isRateLimited', () => {
  it('spots a 429 in a Source error', () => {
    expect(isRateLimited(new Error('NHL 429 for https://x/1'))).toBe(true)
    expect(isRateLimited(new Error('NHL 500 for https://x/4290'))).toBe(false)
  })
})

describe('isTransient', () => {
  it('spots timeouts, 5xx and Cloudflare resets, not a refusal', () => {
    const transient = [
      'ESPN timed out after 8000ms for https://x/1',
      'ESPN 525 for https://x/2',
      'Network connection lost.',
      'internal error; reference = c4j8ollpcq8v44nc58kkq2dq',
      'Durable Object storage operation exceeded timeout which caused object to be reset.',
    ]
    for (const m of transient) expect(isTransient(new Error(m))).toBe(true)
    expect(
      isTransient(Object.assign(new Error('Overloaded'), { retryable: true })),
    ).toBe(true)
    expect(isTransient(new Error('ESPN 403 for https://x/500'))).toBe(false)
    expect(isTransient(new Error('Cannot read properties of null'))).toBe(false)
  })
})
