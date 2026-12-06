/**
 * The Viewer's basics as plain functions of (Viewer, db): who they are,
 * their Follows, Read Marker and League order. Shared by the server
 * functions (./server) and `/api/v1/me` (src/lib/api/v1.ts), so web and
 * native read the same thing (docs/adr/0013). Server-only.
 */

import { and, eq, sql } from 'drizzle-orm'
import type { ViewerContext } from './context'
import type { ViewerProfile } from './session'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { ViewerFollow } from '@/lib/model/timeline'
import type { League } from '@/lib/model/types'
import type { LeagueSettings } from '@/lib/model/leagues'
import type { PriceDisplay } from '@/lib/model/price'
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
import { isAdmin, reportError } from '@/lib/ops/errors'
import { firstRunDoneOf, priceDisplayOf } from '@/lib/viewer/prefs'

/** A Follow with what the UI needs to show it. */
export interface FollowEntry {
  follow: ViewerFollow
  label: string
  detail: string | null
  league: League
  /** The Team's logo, or a Player's current Team's. */
  logoUrl: string | null
  /** A Player's headshot, when the roster sync has one. */
  headshotUrl?: string | null
}

export interface ViewerState {
  viewer: ViewerProfile | null
  follows: Array<FollowEntry>
  /** occurredAt of the newest item the Viewer had seen, if any. */
  readAt: string | null
  /** League order on the Scope row, and which Leagues are hidden. */
  leagues: LeagueSettings
  /** Sees the health page (docs/adr/0005). */
  isAdmin?: boolean
  /** Kalshi prices as cents or as a payout multiplier. */
  priceDisplay?: PriceDisplay
  /** The first-run Follow picker is behind them (finished, skipped or moot). */
  firstRunDone?: boolean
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
      db
        .select({
          order: leagueSettings.order,
          hidden: leagueSettings.hidden,
        })
        .from(leagueSettings)
        .where(eq(leagueSettings.viewerId, viewer.id))
        .get(),
      priceDisplayOf(db, viewer.id),
      firstRunDoneOf(db, viewer.id),
    ])
  return {
    viewer,
    follows: entries,
    readAt: marker?.readAt ?? null,
    leagues: normalizeLeagueSettings(arrangement),
    isAdmin: isAdmin(env, viewer.email),
    priceDisplay,
    firstRunDone,
  }
}
