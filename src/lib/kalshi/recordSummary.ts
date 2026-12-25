/**
 * The Viewer's Record for a range, built on the server for clients that
 * don't run src/lib/kalshi/record.ts themselves (`GET
 * /api/v1/predictions/record/summary`). The web builds the same thing on
 * the device from `/predictions/record`'s entries with the same functions
 * and the same range (./recordRange), so both show the same numbers.
 * Server only.
 */

import { z } from 'zod'
import { readKalshiConnection, readPredictionRecord } from './read'
import { buildRecord, calibrationOf } from './record'
import { RECORD_RANGES, defaultCustomDays, recordRange } from './recordRange'
import type { recordSummarySchema } from '@/lib/api/schemasExtras'
import type { ViewerContext } from '@/lib/viewer/context'
import { shiftDay, timeZoneOrNull } from '@/lib/time/format'
import { UserError } from '@/lib/userError'

const DAY = /^\d{4}-\d{2}-\d{2}$/

const day = z
  .string()
  .regex(DAY, 'Send a day as YYYY-MM-DD')
  .refine(
    (d) => new Date(`${d}T12:00:00Z`).toISOString().slice(0, 10) === d,
    'Send a real day',
  )

export const recordSummaryInput = z
  .object({
    range: z.enum(RECORD_RANGES).default('7d'),
    /** A custom range's first and last days, the Viewer's own (inclusive). */
    from: day.optional(),
    to: day.optional(),
    /** The Viewer's zone: custom days and the trend's days are in it. */
    tz: z
      .string()
      .max(64)
      .refine(
        (zone) => timeZoneOrNull(zone) !== null,
        'Send an IANA time zone, like America/New_York',
      )
      .default('UTC'),
  })
  .refine((v) => !v.from || !v.to || v.from <= v.to, {
    message: 'from must not be after to',
    path: ['from'],
  })

export type RecordSummary = z.output<typeof recordSummarySchema>

export async function readRecordSummary(
  ctx: Pick<ViewerContext, 'db' | 'viewer'>,
  input: z.output<typeof recordSummaryInput>,
  now: number = Date.now(),
): Promise<RecordSummary> {
  const timeZone = input.tz
  // As the web: the last two weeks until days are picked.
  const to = input.to ?? defaultCustomDays(timeZone, now).to
  const custom = { from: input.from ?? shiftDay(to, -13), to }
  if (input.range === 'custom' && custom.from > custom.to)
    throw new UserError('from: must not be after to')
  const range = recordRange(input.range, custom, timeZone, now)
  const [connection, made] = await Promise.all([
    readKalshiConnection(ctx),
    readPredictionRecord(ctx),
  ])
  const linked = connection !== null
  const entries = linked ? made : []
  return {
    linked,
    range: {
      key: input.range,
      from: range.from?.toISOString() ?? null,
      to: range.to?.toISOString() ?? null,
    },
    timeZone,
    record: buildRecord(entries, range, timeZone),
    calibration: calibrationOf(entries, range),
  }
}
