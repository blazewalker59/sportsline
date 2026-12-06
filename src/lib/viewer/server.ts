/**
 * Viewer-owned data (CONTEXT.md, "Viewer"): Follows and the Read Marker.
 *
 * D1 has no row-level security, so every read and write here is scoped by
 * the session's user id from `viewerMiddleware`, the same pattern as
 * dreamteam's `withUser`.
 */

import { createServerFn } from '@tanstack/react-start'
import { and, asc, eq, inArray, like, or, sql } from 'drizzle-orm'
import { z } from 'zod'
import { optionalViewerMiddleware, viewerMiddleware } from './middleware'
import { followEntries, readViewerState } from './read'
import type { FollowEntry, ViewerState } from './read'
import type { League } from '@/lib/model/types'
import type { LeagueSettings } from '@/lib/model/leagues'
import { getCloudflareEnv, getDb } from '@/lib/db'
import {
  follows,
  leagueSettings,
  players,
  readMarkers,
  teams,
  viewerSettings,
} from '@/lib/db/schema'
import { LEAGUES, isCollege } from '@/lib/model/types'
import {
  DEFAULT_LEAGUE_SETTINGS,
  ROW_ITEMS,
  normalizeLeagueSettings,
} from '@/lib/model/leagues'
import { markFirstRunDone } from '@/lib/viewer/prefs'
import { UserError } from '@/lib/userError'

export type { FollowEntry, ViewerState } from './read'

// The read itself lives in ./read, shared with /api/v1 (docs/adr/0013).
/** The session check itself: signed out is an answer here, not an error. */
export const getViewerState = createServerFn({ method: 'GET' })
  .middleware([optionalViewerMiddleware])
  .handler(({ context: { viewer, db } }): Promise<ViewerState> => {
    if (!viewer)
      return Promise.resolve({
        viewer: null,
        follows: [],
        readAt: null,
        leagues: DEFAULT_LEAGUE_SETTINGS,
      })
    return readViewerState({ db, env: getCloudflareEnv(), viewer })
  })

/** Skip the first-run Follow picker; it isn't offered again, on any device. */
export const dismissFirstRun = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .handler(async ({ context: { db, viewerId } }) => {
    await markFirstRunDone(db, viewerId)
  })

/** Show Kalshi prices as cents or as a payout multiplier, everywhere. */
export const setPriceDisplay = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { display: string }) =>
    z.object({ display: z.enum(['cents', 'multiplier']) }).parse(data),
  )
  .handler(async ({ data, context: { db, viewerId } }) => {
    await db
      .insert(viewerSettings)
      .values({ viewerId, priceDisplay: data.display })
      .onConflictDoUpdate({
        target: viewerSettings.viewerId,
        set: { priceDisplay: data.display },
      })
    return data.display
  })

/** Save how the Viewer arranges Leagues; returns the normalized settings. */
export const setLeagueSettings = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { order: Array<string>; hidden: Array<string> }) =>
    z
      .object({
        // Unknown items are dropped by normalizeLeagueSettings.
        order: z.array(z.string().max(16)).max(ROW_ITEMS.length * 2),
        hidden: z.array(z.string().max(16)).max(ROW_ITEMS.length * 2),
      })
      .parse(data),
  )
  .handler(
    async ({ data, context: { db, viewerId } }): Promise<LeagueSettings> => {
      const settings = normalizeLeagueSettings(data)
      const now = new Date().toISOString()
      await db
        .insert(leagueSettings)
        .values({ viewerId, ...settings, updatedAt: now })
        .onConflictDoUpdate({
          target: leagueSettings.viewerId,
          set: { ...settings, updatedAt: now },
        })
      return settings
    },
  )

const followInput = z.object({
  kind: z.enum(['league', 'team', 'player']),
  target: z.string().min(1).max(64),
  following: z.boolean(),
})

export const setFollow = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof followInput>) => followInput.parse(data))
  .handler(
    async ({
      data,
      context: { db, viewerId },
    }): Promise<Array<FollowEntry>> => {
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
            viewerId,
            kind: data.kind,
            target: data.target,
            createdAt: new Date().toISOString(),
          })
          .onConflictDoNothing()
        // Following anything puts the first-run picker behind them.
        await markFirstRunDone(db, viewerId)
      } else {
        await db
          .delete(follows)
          .where(
            and(
              eq(follows.viewerId, viewerId),
              eq(follows.kind, data.kind),
              eq(follows.target, data.target),
            ),
          )
      }
      return followEntries(db, viewerId)
    },
  )

const ISO = z.string().datetime({ offset: true })

/**
 * Move the Read Marker forward (never back: a stale tab can't rewind it).
 * Markers are compared as text, as Plays' occurredAt are, so each is
 * stored in UTC and no later than now: an offset or a future time would
 * sort wrong and pin the marker. A stored one that doesn't (written before
 * this rule) gives way to the new one.
 */
export const markRead = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { readAt: string }) =>
    z.object({ readAt: ISO }).parse(data),
  )
  .handler(async ({ data, context: { db, viewerId } }) => {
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
      .values({ viewerId, readAt, updatedAt: now })
      .onConflictDoUpdate({
        target: readMarkers.viewerId,
        set: {
          readAt: sql`max(${stored}, excluded.read_at)`,
          updatedAt: now,
        },
      })
  })

export type Followable = FollowEntry

/** Teams and Players whose name matches, for the Follows search box. */
export const searchFollowables = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { q: string }) =>
    z.object({ q: z.string().trim().min(2).max(60) }).parse(data),
  )
  .handler(async ({ data }): Promise<Array<Followable>> => {
    const db = getDb()
    const pattern = `%${data.q.replace(/[%_]/g, '')}%`
    const [teamRows, playerRows] = await Promise.all([
      db
        .select({
          id: teams.id,
          name: teams.name,
          abbreviation: teams.abbreviation,
          league: teams.league,
          logoUrl: teams.logoUrl,
        })
        .from(teams)
        .where(or(like(teams.name, pattern), like(teams.abbreviation, pattern)))
        .limit(8),
      db
        .select({
          id: players.id,
          name: players.name,
          league: players.league,
          position: players.position,
          headshotUrl: players.headshotUrl,
          team: sql<
            string | null
          >`(select abbreviation from teams t where t.id = ${players.teamId})`,
          teamLogo: sql<
            string | null
          >`(select logo_url from teams t where t.id = ${players.teamId})`,
        })
        .from(players)
        .where(like(players.name, pattern))
        .orderBy(sql`${players.teamId} is null`, players.name)
        .limit(15),
    ])
    return [
      ...teamRows.map((t) => ({
        follow: { kind: 'team' as const, teamId: t.id },
        label: t.name,
        detail: t.abbreviation,
        league: t.league,
        logoUrl: t.logoUrl,
      })),
      ...playerRows.map((p) => ({
        follow: { kind: 'player' as const, playerId: p.id },
        label: p.name,
        detail: [p.team, p.position].filter(Boolean).join(' · ') || null,
        league: p.league,
        logoUrl: p.teamLogo,
        headshotUrl: p.headshotUrl,
      })),
    ]
  })

/** Every Team in these Leagues, by name, for the first-run Follow picker. */
export const leagueFollowables = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { leagues: Array<string> }) =>
    z
      .object({ leagues: z.array(z.enum(LEAGUES)).min(1).max(LEAGUES.length) })
      .parse(data),
  )
  .handler(async ({ data, context: { db } }): Promise<Array<Followable>> => {
    const rows = await db
      .select({
        id: teams.id,
        name: teams.name,
        abbreviation: teams.abbreviation,
        league: teams.league,
        logoUrl: teams.logoUrl,
      })
      .from(teams)
      .where(inArray(teams.league, data.leagues))
      .orderBy(asc(teams.name))
    return rows.map((t) => ({
      follow: { kind: 'team' as const, teamId: t.id },
      label: t.name,
      detail: t.abbreviation,
      league: t.league,
      logoUrl: t.logoUrl,
    }))
  })
