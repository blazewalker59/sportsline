/**
 * The Viewer's own account changes (CONTEXT.md, "Viewer"): Follows, the
 * Read Marker, League order and price display. Plain functions of `(ViewerContext,
 * validated input)`, shared by the web app's server functions
 * (./server.ts) and `/api/v1` (docs/adr/0013, "Actions from native"), so
 * both validate and behave the same. Server only.
 *
 * D1 has no row-level security, so every write is scoped by the Viewer's
 * id from the context.
 */

import { and, eq, sql } from 'drizzle-orm'
import { z } from 'zod'
import { followEntries } from './read'
import type { FollowEntry } from './read'
import type { ViewerContext } from './context'
import type { League } from '@/lib/model/types'
import type { LeagueSettings } from '@/lib/model/leagues'
import type { PriceDisplay } from '@/lib/model/price'
import {
  follows,
  leagueSettings,
  readMarkers,
  viewerSettings,
} from '@/lib/db/schema'
import { LEAGUES, isCollege } from '@/lib/model/types'
import { ROW_ITEMS, normalizeLeagueSettings } from '@/lib/model/leagues'
import { markFirstRunDone } from '@/lib/viewer/prefs'
import { UserError } from '@/lib/userError'

export const followInput = z
  .object({
    kind: z.enum(['league', 'team', 'player']),
    target: z.string().min(1).max(64),
    following: z.boolean(),
  })
  .meta({ id: 'SetFollowInput' })

/** Follow or unfollow a League, Team or Player; returns every Follow. */
export async function setFollow(
  { db, viewer }: ViewerContext,
  data: z.output<typeof followInput>,
): Promise<Array<FollowEntry>> {
  if (
    data.kind === 'league' &&
    !(LEAGUES as ReadonlyArray<string>).includes(data.target)
  ) {
    throw new UserError('Unknown League')
  }
  if (
    data.following &&
    data.kind === 'league' &&
    isCollege(data.target as League)
  ) {
    throw new UserError(
      'College is followed by Team, or by a Prediction on a Game.',
    )
  }
  if (data.following) {
    await db
      .insert(follows)
      .values({
        viewerId: viewer.id,
        kind: data.kind,
        target: data.target,
        createdAt: new Date().toISOString(),
      })
      .onConflictDoNothing()
    // Following anything puts the first-run picker behind them.
    await markFirstRunDone(db, viewer.id)
  } else {
    await db
      .delete(follows)
      .where(
        and(
          eq(follows.viewerId, viewer.id),
          eq(follows.kind, data.kind),
          eq(follows.target, data.target),
        ),
      )
  }
  return followEntries(db, viewer.id)
}

export const readMarkerInput = z
  .object({ readAt: z.string().datetime({ offset: true }) })
  .meta({ id: 'SetReadMarkerInput' })

/**
 * Move the Read Marker forward (never back: a stale tab can't rewind it).
 * Markers are compared as text, as Plays' occurredAt are, so each is
 * stored in UTC and no later than now: an offset or a future time would
 * sort wrong and pin the marker. A stored one that doesn't (written before
 * this rule) gives way to the new one.
 */
export async function markRead(
  { db, viewer }: ViewerContext,
  data: z.output<typeof readMarkerInput>,
): Promise<void> {
  const now = new Date().toISOString()
  const sent = Date.parse(data.readAt)
  const at = Math.min(sent, Date.parse(now))
  const utc = new Date(at).toISOString()
  // Keep whole seconds whole, as a Source's "…:05Z" occurredAt is: its
  // "…:05.000Z" would sort before the very Play it marks.
  const readAt =
    at === sent && !/\.\d/.test(data.readAt) ? utc.replace('.000Z', 'Z') : utc
  const stored = sql`case when ${readMarkers.readAt} like '%Z' and ${readMarkers.readAt} <= ${now} then ${readMarkers.readAt} else '' end`
  await db
    .insert(readMarkers)
    .values({ viewerId: viewer.id, readAt, updatedAt: now })
    .onConflictDoUpdate({
      target: readMarkers.viewerId,
      set: {
        readAt: sql`max(${stored}, excluded.read_at)`,
        updatedAt: now,
      },
    })
}

export const leagueSettingsInput = z
  .object({
    // Unknown items are dropped by normalizeLeagueSettings.
    order: z.array(z.string().max(16)).max(ROW_ITEMS.length * 2),
    hidden: z.array(z.string().max(16)).max(ROW_ITEMS.length * 2),
  })
  .meta({ id: 'SetLeagueOrderInput' })

/** Save how the Viewer arranges Leagues; returns the normalized settings. */
export async function setLeagueSettings(
  { db, viewer }: ViewerContext,
  data: z.output<typeof leagueSettingsInput>,
): Promise<LeagueSettings> {
  const settings = normalizeLeagueSettings(data)
  const now = new Date().toISOString()
  await db
    .insert(leagueSettings)
    .values({ viewerId: viewer.id, ...settings, updatedAt: now })
    .onConflictDoUpdate({
      target: leagueSettings.viewerId,
      set: { ...settings, updatedAt: now },
    })
  return settings
}

export const priceDisplayInput = z
  .object({ priceDisplay: z.enum(['cents', 'multiplier']) })
  .meta({ id: 'SetPriceDisplayInput' })

/** Show Kalshi prices as cents or as a payout multiplier, everywhere. */
export async function setPriceDisplay(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  data: z.output<typeof priceDisplayInput>,
): Promise<{ priceDisplay: PriceDisplay }> {
  await db
    .insert(viewerSettings)
    .values({ viewerId: viewer.id, priceDisplay: data.priceDisplay })
    .onConflictDoUpdate({
      target: viewerSettings.viewerId,
      set: { priceDisplay: data.priceDisplay },
    })
  return { priceDisplay: data.priceDisplay }
}
