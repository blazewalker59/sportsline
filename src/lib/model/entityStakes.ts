/**
 * The Viewer's stake in a Player or Team, as their pages show it: their
 * open Predictions with a Leg on them, and the Fantasy Matchups the Player
 * is in. Pure: the web's sections run these on what they've read, and
 * `/api/v1/players/:id` and `/teams/:id` run them on the server.
 */

import type { z } from 'zod'
import type {
  fantasyLeagueViewSchema,
  predictionViewSchema,
} from '@/lib/api/schemas'
import type { playerFantasyEntrySchema } from '@/lib/api/entitySchemas'

type Prediction = z.output<typeof predictionViewSchema>
type FantasyLeague = z.output<typeof fantasyLeagueViewSchema>
export type PlayerFantasyEntry = z.output<typeof playerFantasyEntrySchema>

/** Open Predictions with a Leg on this Player (or, given none, Team). */
export function predictionsOn<TPrediction extends Prediction>(
  predictions: ReadonlyArray<TPrediction>,
  on: { playerId?: string; teamId?: string },
): Array<TPrediction> {
  return predictions.filter(
    (p) =>
      p.status === 'open' &&
      p.legs.some((l) =>
        on.playerId
          ? l.playerId === on.playerId
          : on.teamId && l.teamId === on.teamId,
      ),
  )
}

/** The Viewer's Fantasy teams this Player is on, or is facing them on. */
export function fantasyEntries(
  leagues: ReadonlyArray<FantasyLeague>,
  playerId: string,
): Array<PlayerFantasyEntry> {
  return leagues.flatMap((league) => {
    const m = league.matchup
    if (!league.enabled || !m) return []
    return (
      [
        ['mine', m.mine],
        ['opponent', m.opponent],
      ] as const
    ).flatMap(([side, team]) => {
      const player = team?.lineup.find((p) => p.playerId === playerId)
      return player && team
        ? [
            {
              league: {
                id: league.id,
                sport: league.sport,
                provider: league.provider,
                name: league.name,
                teamName: league.teamName,
              },
              side,
              team: team.name,
              player,
            },
          ]
        : []
    })
  })
}
