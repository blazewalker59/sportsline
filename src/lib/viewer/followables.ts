/**
 * Follows to offer the Viewer, as plain functions of (Viewer, validated
 * input), so the server functions (./server) and `/api/v1/follows/search`
 * and `/follows/teams` (src/lib/api/entityRoutes.ts) run the same code
 * (docs/adr/0013). Server-only.
 */

import { asc, inArray, like, or, sql } from 'drizzle-orm'
import { z } from 'zod'
import type { FollowEntry } from './read'
import type { ViewerContext } from './context'
import { players, teams } from '@/lib/db/schema'
import { LEAGUES } from '@/lib/model/types'

export type Followable = FollowEntry

export const followablesSearchInput = z.object({
  q: z.string().trim().min(2).max(60),
})

export const leagueFollowablesInput = z.object({
  leagues: z.array(z.enum(LEAGUES)).min(1).max(LEAGUES.length),
})

/** Teams (up to 8) and Players (up to 15) whose name matches. */
export async function readFollowables(
  { db }: Pick<ViewerContext, 'db'>,
  data: z.output<typeof followablesSearchInput>,
): Promise<Array<Followable>> {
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
}

/** Every Team in these Leagues, by name, for the first-run Follow picker. */
export async function readLeagueFollowables(
  { db }: Pick<ViewerContext, 'db'>,
  data: z.output<typeof leagueFollowablesInput>,
): Promise<Array<Followable>> {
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
}
