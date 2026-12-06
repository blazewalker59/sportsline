/**
 * The Record's ranges (CONTEXT.md, "Record"): the last 7 or 30 days, all
 * time, or a custom span of the Viewer's own days. The web's Record view
 * and `GET /api/v1/predictions/record/summary` both turn a choice into
 * instants here, so they count the same Predictions. Pure, and light
 * enough for the browser (no zod).
 */

import type { Range } from './record'
import { dayOf, shiftDay, startOfDay } from '@/lib/time/format'

/** The range switch's choices, in its order. */
export const RECORD_RANGES = ['7d', '30d', 'all', 'custom'] as const
export type RecordRangeKey = (typeof RECORD_RANGES)[number]

const DAY_MS = 86_400_000

/** A custom range's days when none were picked: the last two weeks. */
export function defaultCustomDays(
  timeZone: string,
  now: number = Date.now(),
): { from: string; to: string } {
  const to = dayOf(now, timeZone)
  return { from: shiftDay(to, -13), to }
}

/** The instants a range counts: `from` inclusive, `to` exclusive (null: open). */
export function recordRange(
  key: RecordRangeKey,
  custom: { from: string; to: string },
  timeZone: string,
  now: number = Date.now(),
): Range {
  if (key === '7d') return { from: new Date(now - 7 * DAY_MS), to: null }
  if (key === '30d') return { from: new Date(now - 30 * DAY_MS), to: null }
  if (key === 'custom')
    return {
      from: startOfDay(custom.from, timeZone),
      to: startOfDay(shiftDay(custom.to, 1), timeZone),
    }
  return { from: null, to: null }
}
