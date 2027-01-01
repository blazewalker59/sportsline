/**
 * Who has a Player in each of the Viewer's own Fantasy leagues (CONTEXT.md,
 * "Rostered"): from the rosters each league's last sync kept, so it asks no
 * provider anything. Matched as a sync matches a Lineup: by ESPN id where
 * our Source is ESPN, else by name, told apart by their real Team. A league
 * that can't be checked is named as such, never as one where they're free.
 * Server only.
 */

import { and, eq } from 'drizzle-orm'
import { byLeagueOrder } from './leagueRow'
import { SPORTS } from './sports'
import { attachOurs } from './sync'
import type { z } from 'zod'
import type { playerRostersSchema } from '@/lib/api/entitySchemas'
import type { playerIdInput } from '@/lib/players/read'
import type { ViewerContext } from '@/lib/viewer/context'
import { fantasyLeagues, players, sourceIds } from '@/lib/db/schema'
import { normalizePlayerName } from '@/lib/kalshi/match'
import { sealer } from '@/lib/sealed/keys'

export type PlayerRosters = z.output<typeof playerRostersSchema>
export type PlayerRoster = PlayerRosters['teams'][number]

/** Rosters kept longer ago than this say nothing about today. */
export const ROSTERS_GOOD_FOR_MS = 3 * 24 * 3_600_000

export async function readPlayerRosters(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  { playerId }: z.output<typeof playerIdInput>,
  now = new Date(),
): Promise<PlayerRosters> {
  const nobody: PlayerRosters = { teams: [], unread: [] }
  const player = await db
    .select({ name: players.name, league: players.league })
    .from(players)
    .where(eq(players.id, playerId))
    .get()
  if (!player) return nobody
  const s = await sealer(db, viewer.id)
  const rows = await db
    .select({
      id: fantasyLeagues.id,
      sport: fantasyLeagues.sport,
      provider: fantasyLeagues.provider,
      name: fantasyLeagues.name,
      position: fantasyLeagues.position,
      teamId: fantasyLeagues.teamId,
      rosters: fantasyLeagues.rosters,
    })
    .from(fantasyLeagues)
    .where(
      and(
        eq(fantasyLeagues.viewerId, viewer.id),
        eq(fantasyLeagues.enabled, true),
      ),
    )
  const leagues = s
    .opened(
      fantasyLeagues,
      rows.filter((l) => SPORTS[l.sport].league === player.league),
    )
    // As their leagues are listed (./read.ts).
    .sort(byLeagueOrder)
  if (leagues.length === 0) return nobody

  // Their ESPN id, where ESPN's leagues and our Players share it.
  const source = leagues.some((l) => l.provider === 'espn')
    ? SPORTS[leagues[0].sport].playerSource
    : null
  const espnIds = source
    ? (
        await db
          .select({ id: sourceIds.sourceId })
          .from(sourceIds)
          .where(
            and(
              eq(sourceIds.entity, 'player'),
              eq(sourceIds.source, source),
              eq(sourceIds.internalId, playerId),
            ),
          )
      ).map((r) => Number(r.id))
    : []
  const name = normalizePlayerName(player.name)

  const found = await Promise.all(
    leagues.map(
      async ({ rosters, teamId, id, sport, provider, name: title }) => {
        const league = { id, sport, provider, name: title }
        const unread = { teams: [], unread: [league.name] }
        if (
          !rosters ||
          rosters.teams.length === 0 ||
          now.getTime() - Date.parse(rosters.at) > ROSTERS_GOOD_FOR_MS
        )
          return unread
        const on = (t: (typeof rosters.teams)[number]) => ({
          teams: [{ league, team: t.name, mine: t.teamId === teamId }],
          unread: [],
        })
        if (league.provider === 'espn' && source) {
          const team = rosters.teams.find((t) =>
            t.players.some((p) => espnIds.includes(p.espnId)),
          )
          return team ? on(team) : nobody
        }
        const named = rosters.teams.flatMap((t) =>
          t.players
            .filter((p) => normalizePlayerName(p.name) === name)
            .map((p) => ({
              team: t,
              espnId: p.espnId,
              name: p.name,
              proTeamId: p.proTeamId ?? null,
              playerId: null as string | null,
              // Another provider's id isn't ESPN's, whatever its number.
              ...(league.provider === 'espn'
                ? {}
                : { sourcePlayerId: String(p.espnId) }),
            })),
        )
        if (named.length === 0) return nobody
        await attachOurs(db, league, named)
        const hit = named.find((p) => p.playerId === playerId)
        if (hit) return on(hit.team)
        // Someone by their name is on a team, and it can't be told who.
        return named.some((p) => !p.playerId) ? unread : nobody
      },
    ),
  )
  return {
    teams: found.flatMap((f) => f.teams),
    unread: found.flatMap((f) => f.unread),
  }
}
