/**
 * Whether Live Activities are on, and for whom (docs/adr/0017): rows in
 * `live_activity_switch`, so turning them off needs no deploy. No row, or
 * a table that can't be read, is off. Each isolate remembers the answer
 * for half a minute. Server only.
 */

import type { Database } from '@/lib/db'
import { safeMessage } from '@/lib/ops/redact'
import { liveActivitySwitch } from '@/lib/db/schema'

/** The row that turns it on for everyone. */
export const EVERYONE = '*'
export const SWITCH_REMEMBERED_MS = 30_000

let kept: { at: number; on: ReadonlySet<string> } | null = null

export async function cardsOn(
  db: Database,
  now = Date.now(),
): Promise<(viewerId: string) => boolean> {
  if (!kept || now - kept.at >= SWITCH_REMEMBERED_MS || now < kept.at) {
    const on = await db
      .select({ viewerId: liveActivitySwitch.viewerId })
      .from(liveActivitySwitch)
      .then(
        (rows) => new Set(rows.map((r) => r.viewerId)),
        (error: unknown) => {
          console.warn('[live-card] switch unreadable: off', safeMessage(error))
          return new Set<string>()
        },
      )
    kept = { at: now, on }
  }
  const { on } = kept
  return (viewerId) => on.has(EVERYONE) || on.has(viewerId)
}

/** For tests: read it again now. */
export function forgetSwitch(): void {
  kept = null
}
