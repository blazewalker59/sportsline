/**
 * The Viewer's basics as plain functions of (Viewer, db): who they are,
 * their Follows, Read Marker and League order. Shared by the server
 * functions (./server) and `/api/v1/me` (src/lib/api/v1.ts), so web and
 * native read the same thing (docs/adr/0013). Server-only.
 */

import { and, eq, sql } from 'drizzle-orm'
import type { z } from 'zod'
import type {
  followEntrySchema,
  meSchema,
  viewerSchema,
} from '@/lib/api/schemas'
import type { ViewerContext } from './context'
import type { ViewerProfile } from './session'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { League } from '@/lib/model/types'
import type { LeagueSettings } from '@/lib/model/leagues'
import {
  follows,
  leagueSettings,
  players,
  readMarkers,
  teams,
} from '@/lib/db/schema'
import { LEAGUES, isCollege } from '@/lib/model/types'
import { normalizeLeagueSettings } from '@/lib/model/leagues'
import { startViewerSync } from '@/lib/live/startViewerSync'
import { reportError } from '@/lib/ops/errors'
import { firstRunDoneOf, priceDisplayOf } from '@/lib/viewer/prefs'

/** A Follow with what the UI needs to show it. */
export type FollowEntry = z.output<typeof followEntrySchema>

/** `/me`'s shape, signed out too (viewer null). */
export type ViewerState = Omit<z.output<typeof meSchema>, 'viewer'> & {
  viewer: ViewerProfile | null
  /** The owner, on the web only (docs/adr/0018); absent for anyone else. */
  isAdmin?: true
}

const LEAGUE_LABELS: Record<League, string> = {
  mlb: 'MLB',
  nba: 'NBA',
  nfl: 'NFL',
  cfb: 'College Football',
  cbb: 'College Basketball',
  nhl: 'NHL',
}

export async function followEntries(
  db: Database,
  viewerId: string,
): Promise<Array<FollowEntry>> {
  const rows = await db
    .select({
      kind: follows.kind,
      target: follows.target,
      teamName: teams.name,
      teamLeague: teams.league,
      teamLogo: teams.logoUrl,
      playerName: players.name,
      playerLeague: players.league,
      playerPosition: players.position,
      playerHeadshot: players.headshotUrl,
      playerTeam: sql<
        string | null
      >`(select abbreviation from teams t where t.id = ${players.teamId})`,
      playerTeamLogo: sql<
        string | null
      >`(select logo_url from teams t where t.id = ${players.teamId})`,
    })
    .from(follows)
    .leftJoin(
      teams,
      and(eq(follows.kind, 'team'), eq(teams.id, follows.target)),
    )
    .leftJoin(
      players,
      and(eq(follows.kind, 'player'), eq(players.id, follows.target)),
    )
    .where(eq(follows.viewerId, viewerId))
    .orderBy(follows.createdAt)

  return rows.flatMap((r): Array<FollowEntry> => {
    switch (r.kind) {
      case 'league': {
        const league = r.target as League
        // A college League is opted into Game by Game, never followed whole.
        if (!LEAGUES.includes(league) || isCollege(league)) return []
        return [
          {
            follow: { kind: 'league', league },
            label: LEAGUE_LABELS[league],
            detail: null,
            league,
            logoUrl: null,
          },
        ]
      }
      case 'team':
        if (!r.teamName || !r.teamLeague) return []
        return [
          {
            follow: { kind: 'team', teamId: r.target },
            label: r.teamName,
            detail: null,
            league: r.teamLeague,
            logoUrl: r.teamLogo,
          },
        ]
      case 'player':
        if (!r.playerName || !r.playerLeague) return []
        return [
          {
            follow: { kind: 'player', playerId: r.target },
            label: r.playerName,
            detail:
              [r.playerTeam, r.playerPosition].filter(Boolean).join(' · ') ||
              null,
            league: r.playerLeague,
            logoUrl: r.playerTeamLogo,
            headshotUrl: r.playerHeadshot,
          },
        ]
    }
  })
}

/** The Viewer's League row: its order and hidden Leagues, made whole. */
export async function readLeagueSettings(
  db: Database,
  viewerId: string,
): Promise<LeagueSettings> {
  const row = await db
    .select({ order: leagueSettings.order, hidden: leagueSettings.hidden })
    .from(leagueSettings)
    .where(eq(leagueSettings.viewerId, viewerId))
    .get()
  return normalizeLeagueSettings(row)
}

/** Last time each Viewer's ViewerSync was started from this isolate. */
const kicked = new Map<string, number>()
const KICK_EVERY_MS = 5 * 60_000

/**
 * Opening the app keeps the Viewer's own syncing running (docs/adr/0005):
 * idempotent, so at most every few minutes per isolate, and never awaited.
 */
function keepSyncing(env: CloudflareEnv, viewerId: string): void {
  const last = kicked.get(viewerId) ?? 0
  if (Date.now() - last < KICK_EVERY_MS) return
  kicked.set(viewerId, Date.now())
  void startViewerSync(env, viewerId).catch((error: unknown) =>
    reportError(env, 'viewer-sync', error, { viewerId }),
  )
}

export type ViewerView = z.output<typeof viewerSchema>

/**
 * `/api/v1/viewer`: the part of a Viewer's state every client shares (who,
 * Follows, Read Marker, League row, price display) and their Timeline tabs.
 * The web-only rest of ViewerState (firstRunDone) stays with /me.
 */
export function viewerView(
  state: ViewerState & { viewer: ViewerProfile },
  scopes: ViewerView['scopes'],
  device: NonNullable<ViewerView['device']> | null,
): ViewerView {
  return {
    viewer: state.viewer,
    follows: state.follows,
    readAt: state.readAt,
    leagues: state.leagues,
    priceDisplay: state.priceDisplay ?? 'cents',
    scopes,
    device,
  }
}

/**
 * A signed-in Viewer's state. Opening the app (web or native) also keeps
 * their own syncing running.
 */
export async function readViewerState({
  db,
  env,
  viewer,
}: ViewerContext): Promise<ViewerState & { viewer: ViewerProfile }> {
  keepSyncing(env, viewer.id)
  const [entries, marker, arrangement, priceDisplay, firstRunDone] =
    await Promise.all([
      followEntries(db, viewer.id),
      db
        .select({ readAt: readMarkers.readAt })
        .from(readMarkers)
        .where(eq(readMarkers.viewerId, viewer.id))
        .get(),
      readLeagueSettings(db, viewer.id),
      priceDisplayOf(db, viewer.id),
      firstRunDoneOf(db, viewer.id),
    ])
  return {
    viewer,
    follows: entries,
    readAt: marker?.readAt ?? null,
    leagues: arrangement,
    priceDisplay,
    firstRunDone,
  }
}
