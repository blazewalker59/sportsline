/**
 * Viewer-owned data (CONTEXT.md, "Viewer"): Follows and the Read Marker.
 *
 * D1 has no row-level security, so every read and write here is scoped by
 * the session's user id from `viewerMiddleware`, the same pattern as
 * dreamteam's `withUser`.
 */

import { createServerFn } from '@tanstack/react-start'
import { asc, inArray, like, or, sql } from 'drizzle-orm'
import { z } from 'zod'
import { optionalViewerMiddleware, viewerMiddleware } from './middleware'
import { readViewerState } from './read'
import {
  followInput,
  leagueSettingsInput,
  readMarkerInput,
  setFollow as saveFollow,
  setLeagueSettings as saveLeagueSettings,
  markRead as saveReadMarker,
} from './actions'
import type { FollowEntry, ViewerState } from './read'
import type { LeagueSettings } from '@/lib/model/leagues'
import { getCloudflareEnv, getDb } from '@/lib/db'
import { players, teams, viewerSettings } from '@/lib/db/schema'
import { LEAGUES } from '@/lib/model/types'
import { DEFAULT_LEAGUE_SETTINGS } from '@/lib/model/leagues'
import { markFirstRunDone } from '@/lib/viewer/prefs'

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
  .validator((data: z.input<typeof leagueSettingsInput>) =>
    leagueSettingsInput.parse(data),
  )
  .handler(({ data, context: { db, viewer } }): Promise<LeagueSettings> =>
    saveLeagueSettings({ db, env: getCloudflareEnv(), viewer }, data),
  )

// The writes live in ./actions, shared with /api/v1 (docs/adr/0013).
export const setFollow = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof followInput>) => followInput.parse(data))
  .handler(({ data, context: { db, viewer } }): Promise<Array<FollowEntry>> =>
    saveFollow({ db, env: getCloudflareEnv(), viewer }, data),
  )

/** Move the Read Marker forward (never back): see ./actions. */
export const markRead = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof readMarkerInput>) =>
    readMarkerInput.parse(data),
  )
  .handler(({ data, context: { db, viewer } }) =>
    saveReadMarker({ db, env: getCloudflareEnv(), viewer }, data),
  )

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
