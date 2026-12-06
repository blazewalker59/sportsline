/**
 * The Viewer's Fantasy reads as plain functions of (Viewer, db): their
 * ESPN and Sleeper links, their leagues with each one's Matchup, and one
 * league's page. Shared by the server functions (./server) and
 * `/api/v1/fantasy` (src/lib/api/v1.ts), so web and native read the same
 * thing (docs/adr/0013). Only what's stored: nothing here calls ESPN or
 * Sleeper. Server-only.
 */

import { and, desc, eq, sql } from 'drizzle-orm'
import { currentLeaders } from './leaders'
import type { MatchupView } from './matchup'
import type { FantasySport } from './sports'
import type { ScoringLeaders } from './leaders'
import type { Standings } from './standings'
import type { ViewerContext } from '@/lib/viewer/context'
import { espnAccounts, fantasyLeagues, sleeperAccounts } from '@/lib/db/schema'

type Reader = Pick<ViewerContext, 'db' | 'viewer'>

export interface EspnConnection {
  status: 'ok' | 'error'
  lastError: string | null
  syncedAt: string | null
  /** Roster moves turned on (docs/adr/0010). */
  movesEnabled: boolean
}

export interface SleeperConnection {
  username: string
  status: 'ok' | 'error'
  lastError: string | null
  syncedAt: string | null
}

export interface FantasyLeagueView {
  id: string
  sport: FantasySport
  provider: 'espn' | 'sleeper'
  name: string
  teamName: string | null
  enabled: boolean
  /** Who Has? offered from this league (opted into). */
  whoHasEnabled: boolean
  lastError: string | null
  updatedAt: string
  matchup: MatchupView | null
}

/**
 * One of the Viewer's leagues for its page: the league, its Standings and
 * its Scoring leaders.
 */
export interface FantasyLeaguePage {
  league: FantasyLeagueView
  standings: Standings | null
  leaders: ScoringLeaders | null
}

export async function readEspnConnection({
  db,
  viewer,
}: Reader): Promise<EspnConnection | null> {
  const row = await db
    .select()
    .from(espnAccounts)
    .where(eq(espnAccounts.viewerId, viewer.id))
    .get()
  return row
    ? {
        status: row.status,
        lastError: row.lastError,
        syncedAt: row.syncedAt,
        movesEnabled: row.movesEnabled,
      }
    : null
}

export async function readSleeperConnection({
  db,
  viewer,
}: Reader): Promise<SleeperConnection | null> {
  const row = await db
    .select()
    .from(sleeperAccounts)
    .where(eq(sleeperAccounts.viewerId, viewer.id))
    .get()
  return row
    ? {
        username: row.username,
        status: row.status,
        lastError: row.lastError,
        syncedAt: row.syncedAt,
      }
    : null
}

export const LEAGUE_VIEW = {
  id: fantasyLeagues.id,
  sport: fantasyLeagues.sport,
  provider: fantasyLeagues.provider,
  name: fantasyLeagues.name,
  teamName: fantasyLeagues.teamName,
  enabled: fantasyLeagues.enabled,
  whoHasEnabled: fantasyLeagues.whoHasEnabled,
  lastError: fantasyLeagues.lastError,
  updatedAt: fantasyLeagues.updatedAt,
  matchup: fantasyLeagues.matchup,
}

export function leagueView(
  r: Pick<typeof fantasyLeagues.$inferSelect, keyof typeof LEAGUE_VIEW>,
): FantasyLeagueView {
  return {
    id: r.id,
    sport: r.sport,
    provider: r.provider,
    name: r.name,
    teamName: r.teamName,
    enabled: r.enabled,
    whoHasEnabled: r.whoHasEnabled,
    lastError: r.lastError,
    updatedAt: r.updatedAt,
    matchup: r.matchup ?? null,
  }
}

/** Every league of the Viewer's, in their order, each with its Matchup. */
export async function readFantasyLeagues({
  db,
  viewer,
}: Reader): Promise<Array<FantasyLeagueView>> {
  const rows = await db
    .select(LEAGUE_VIEW)
    .from(fantasyLeagues)
    .where(eq(fantasyLeagues.viewerId, viewer.id))
    // The Viewer's order; leagues they haven't placed after, by sport.
    .orderBy(
      sql`${fantasyLeagues.position} is null`,
      fantasyLeagues.position,
      desc(fantasyLeagues.enabled),
      fantasyLeagues.sport,
      fantasyLeagues.name,
    )
  return rows.map(leagueView)
}

/** One of the Viewer's leagues for its page; null when it isn't theirs. */
export async function readFantasyLeague(
  { db, viewer }: Reader,
  leagueId: string,
): Promise<FantasyLeaguePage | null> {
  const row = await db
    .select({
      ...LEAGUE_VIEW,
      standings: fantasyLeagues.standings,
      leaders: fantasyLeagues.leaders,
    })
    .from(fantasyLeagues)
    .where(
      and(
        eq(fantasyLeagues.id, leagueId),
        eq(fantasyLeagues.viewerId, viewer.id),
      ),
    )
    .get()
  return row
    ? {
        league: leagueView(row),
        standings: row.standings ?? null,
        leaders: currentLeaders(row.leaders ?? null),
      }
    : null
}
