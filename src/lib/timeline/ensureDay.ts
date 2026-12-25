/**
 * Opening a past Sports Day for a Viewer: make sure it has its Games. If
 * none are stored, sync that day's schedules so each finished Game is
 * backfilled once. Idempotent; a League found to have no Games that day
 * isn't asked again for a while (./pastDay). Shared by the web's server
 * function and `/api/v1` (docs/adr/0013). Server only.
 */

import { z } from 'zod'
import { BACKFILL_DAYS } from './days'
import { syncPastDay } from './pastDay'
import type { ensuredDaySchema } from '@/lib/api/schemasExtras'
import type { CloudflareEnv, Database } from '@/lib/db'
import { isRateLimited } from '@/lib/live/pacing'
import { syncLeague } from '@/lib/live/schedule'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'
import { reportError } from '@/lib/ops/errors'
import { ACTIVE_LEAGUES } from '@/lib/sources'

/** A day in the calendar, not just one shaped like it. */
const isRealDay = (day: string) => {
  const at = new Date(`${day}T12:00:00Z`)
  return !Number.isNaN(at.getTime()) && at.toISOString().startsWith(day)
}

export const ensureDayInput = z.object({
  sportsDay: z
    .string()
    .regex(/^\d{4}-\d{2}-\d{2}$/, 'Send a day as YYYY-MM-DD')
    .refine(isRealDay, 'Send a real day'),
})

export type EnsuredDay = z.output<typeof ensuredDaySchema>

/**
 * How many Games the day has, and whether they were stored just now, with
 * their Plays still loading. Today, days ahead and days too old to
 * backfill are left alone: 0 Games, not loading.
 */
export async function ensureDay(
  { db, env }: { db: Database; env: CloudflareEnv },
  { sportsDay }: z.output<typeof ensureDayInput>,
  now = new Date(),
): Promise<EnsuredDay> {
  const today = sportsDayOf(now)
  const oldest = shiftSportsDay(today, -BACKFILL_DAYS)
  if (sportsDay >= today || sportsDay < oldest)
    return { games: 0, loading: false }
  const result = await syncPastDay(
    db,
    sportsDay,
    now,
    ACTIVE_LEAGUES,
    (league) => syncLeague(env, league, sportsDay, now),
  )
  // A rate limit clears itself; the next open tries that League again.
  for (const failure of result.failures) {
    if (!isRateLimited(failure))
      await reportError(env, 'schedule', failure, { sportsDay })
  }
  return { games: result.games, loading: result.synced && result.games > 0 }
}
