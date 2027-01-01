/**
 * The Viewer's Fantasy reads as plain functions of (Viewer, db): their
 * ESPN and Sleeper links, their leagues with each one's Matchup, and one
 * league's page. Shared by the server functions (./server) and
 * `/api/v1/fantasy` (src/lib/api/v1.ts), so web and native read the same
 * thing (docs/adr/0013). Only what's stored: nothing here calls ESPN or
 * Sleeper. Server-only.
 */

import { and, eq } from 'drizzle-orm'
import { currentGuard } from './guard'
import { currentLeaders } from './leaders'
import { byLeagueOrder } from './leagueRow'
import type { z } from 'zod'
import type {
  espnConnectionSchema,
  fantasyLeaguePageSchema,
  fantasyLeagueViewSchema,
  sleeperConnectionSchema,
} from '@/lib/api/schemas'
import type { GuardRead } from './guard'
import type { ViewerContext } from '@/lib/viewer/context'
import {
  espnAccounts,
  fantasyLeagues,
  lineupGuards,
  sleeperAccounts,
} from '@/lib/db/schema'
import { sealer } from '@/lib/sealed/keys'

type Reader = Pick<ViewerContext, 'db' | 'viewer'>

export type EspnConnection = z.output<typeof espnConnectionSchema>

export type SleeperConnection = z.output<typeof sleeperConnectionSchema>

export type FantasyLeagueView = z.output<typeof fantasyLeagueViewSchema>

/**
 * One of the Viewer's leagues for its page: the league, its Standings and
 * its Scoring leaders.
 */
export type FantasyLeaguePage = z.output<typeof fantasyLeaguePageSchema>

export async function readEspnConnection({
  db,
  viewer,
}: Reader): Promise<EspnConnection | null> {
  const row = await db
    .select({
      status: espnAccounts.status,
      lastError: espnAccounts.lastError,
      syncedAt: espnAccounts.syncedAt,
      movesEnabled: espnAccounts.movesEnabled,
      found: espnAccounts.found,
    })
    .from(espnAccounts)
    .where(eq(espnAccounts.viewerId, viewer.id))
    .get()
  return row
    ? {
        status: row.status,
        lastError: row.lastError,
        syncedAt: row.syncedAt,
        movesEnabled: row.movesEnabled,
        profile: row.found?.profile ?? null,
      }
    : null
}

export async function readSleeperConnection({
  db,
  viewer,
}: Reader): Promise<SleeperConnection | null> {
  const s = await sealer(db, viewer.id)
  const row = s.maybe(
    sleeperAccounts,
    await db
      .select({
        viewerId: sleeperAccounts.viewerId,
        username: sleeperAccounts.username,
        status: sleeperAccounts.status,
        lastError: sleeperAccounts.lastError,
        syncedAt: sleeperAccounts.syncedAt,
      })
      .from(sleeperAccounts)
      .where(eq(sleeperAccounts.viewerId, viewer.id))
      .get(),
  )
  return row
    ? {
        username: row.username,
        status: row.status,
        lastError: row.lastError,
        syncedAt: row.syncedAt,
      }
    : null
}

const LEAGUE_VIEW = {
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
  position: fantasyLeagues.position,
}

const GUARD_VIEW = {
  leagueRowId: lineupGuards.leagueRowId,
  read: lineupGuards.read,
}

function leagueView(
  r: Pick<typeof fantasyLeagues.$inferSelect, keyof typeof LEAGUE_VIEW>,
  kept: GuardRead | null,
): FantasyLeagueView {
  const guard = r.enabled ? currentGuard(kept, Date.now()) : null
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
    ...(guard && { guard }),
  }
}

/** Every league of the Viewer's, in their order, each with its Matchup. */
export async function readFantasyLeagues({
  db,
  viewer,
}: Reader): Promise<Array<FantasyLeagueView>> {
  const s = await sealer(db, viewer.id)
  const rows = await db
    .select({ league: LEAGUE_VIEW, guard: GUARD_VIEW })
    .from(fantasyLeagues)
    .leftJoin(lineupGuards, eq(lineupGuards.leagueRowId, fantasyLeagues.id))
    .where(eq(fantasyLeagues.viewerId, viewer.id))
  return rows
    .map(({ league, guard }) => ({
      league: s.open(fantasyLeagues, league),
      guard: guard && s.open(lineupGuards, guard).read,
    }))
    .sort((a, b) => byLeagueOrder(a.league, b.league))
    .map(({ league, guard }) => leagueView(league, guard))
}

/** One of the Viewer's leagues for its page; null when it isn't theirs. */
export async function readFantasyLeague(
  { db, viewer }: Reader,
  leagueId: string,
): Promise<FantasyLeaguePage | null> {
  const s = await sealer(db, viewer.id)
  const row = await db
    .select({
      league: {
        ...LEAGUE_VIEW,
        standings: fantasyLeagues.standings,
        leaders: fantasyLeagues.leaders,
      },
      guard: GUARD_VIEW,
    })
    .from(fantasyLeagues)
    .leftJoin(lineupGuards, eq(lineupGuards.leagueRowId, fantasyLeagues.id))
    .where(
      and(
        s.is(fantasyLeagues.id, leagueId),
        eq(fantasyLeagues.viewerId, viewer.id),
      ),
    )
    .get()
  if (!row) return null
  const league = s.open(fantasyLeagues, row.league)
  return {
    league: leagueView(
      league,
      row.guard && s.open(lineupGuards, row.guard).read,
    ),
    standings: league.standings ?? null,
    leaders: currentLeaders(league.leaders ?? null),
  }
}
