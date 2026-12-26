/**
 * Whose card a Game belongs on (docs/adr/0017): Viewers with a registered
 * phone who hold an open Prediction on it, start one of its Players in
 * Fantasy, or follow one of its Teams, where that source's Alerts aren't
 * off. Not a League or Player Follow, nor only an opponent's Starters.
 * Starts from the phones, so with none it reads next to nothing.
 */

import { and, countDistinct, eq, inArray } from 'drizzle-orm'
import { cardsOn } from './switch'
import type { CardStakeIn } from './facts'
import type { Database } from '@/lib/db'
import {
  alertSettings,
  fantasyLeagues,
  fantasyPlayers,
  follows,
  liveActivityPhones,
  players,
  predictionLegs,
  predictions,
  pushSubscriptions,
} from '@/lib/db/schema'
import { DEFAULT_LEVELS } from '@/lib/push/alerts'
import { chunk } from '@/lib/live/identity'

export async function interestedIn(
  db: Database,
  game: { id: string; teamIds: [string, string] },
): Promise<Map<string, CardStakeIn>> {
  const on = await cardsOn(db)
  const phones = await db
    .selectDistinct({
      viewerId: liveActivityPhones.viewerId,
      following: alertSettings.following,
      predictions: alertSettings.predictions,
      fantasy: alertSettings.fantasy,
    })
    .from(liveActivityPhones)
    .innerJoin(
      pushSubscriptions,
      eq(pushSubscriptions.tokenId, liveActivityPhones.tokenId),
    )
    .leftJoin(
      alertSettings,
      eq(alertSettings.viewerId, liveActivityPhones.viewerId),
    )
  const viewers = phones.filter((p) => on(p.viewerId))
  const out = new Map<string, CardStakeIn>()
  const stake = (viewerId: string) => {
    const s = out.get(viewerId) ?? {
      prediction: false,
      starters: 0,
      followed: false,
    }
    out.set(viewerId, s)
    return s
  }
  const wanting = (source: 'following' | 'predictions' | 'fantasy') =>
    chunk(
      viewers
        .filter((v) => (v[source] ?? DEFAULT_LEVELS[source]) !== 'off')
        .map((v) => v.viewerId),
      80,
    )
  for (const part of wanting('predictions'))
    for (const r of await db
      .selectDistinct({ viewerId: predictions.viewerId })
      .from(predictionLegs)
      .innerJoin(predictions, eq(predictions.id, predictionLegs.predictionId))
      .where(
        and(
          eq(predictionLegs.gameId, game.id),
          eq(predictions.status, 'open'),
          inArray(predictions.viewerId, part),
        ),
      ))
      stake(r.viewerId).prediction = true
  for (const part of wanting('fantasy'))
    for (const r of await db
      .select({
        viewerId: fantasyLeagues.viewerId,
        starters: countDistinct(fantasyPlayers.playerId),
      })
      .from(fantasyLeagues)
      .innerJoin(
        fantasyPlayers,
        and(
          eq(fantasyPlayers.leagueRowId, fantasyLeagues.id),
          eq(fantasyPlayers.side, 'mine'),
          eq(fantasyPlayers.starter, true),
        ),
      )
      .innerJoin(players, eq(players.id, fantasyPlayers.playerId))
      .where(
        and(
          inArray(fantasyLeagues.viewerId, part),
          eq(fantasyLeagues.enabled, true),
          inArray(players.teamId, game.teamIds),
        ),
      )
      .groupBy(fantasyLeagues.viewerId))
      stake(r.viewerId).starters = r.starters
  for (const part of wanting('following'))
    for (const r of await db
      .selectDistinct({ viewerId: follows.viewerId })
      .from(follows)
      .where(
        and(
          inArray(follows.viewerId, part),
          eq(follows.kind, 'team'),
          inArray(follows.target, game.teamIds),
        ),
      ))
      stake(r.viewerId).followed = true
  return out
}
