/**
 * Whose card a Game belongs on (docs/adr/0017): Viewers with a registered
 * phone who hold an open Prediction on it, start one of its Players in
 * Fantasy, or follow one of its Teams, where that source's Alerts aren't
 * off. Not a League or Player Follow, nor only an opponent's Starters.
 * Starts from the phones, so with none it reads next to nothing.
 */

import { and, eq, inArray } from 'drizzle-orm'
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
import { sealer } from '@/lib/sealed/keys'
import { inJson } from '@/lib/timeline/coverage'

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
  const s = await sealer(
    db,
    viewers.map((v) => v.viewerId),
  )
  const out = new Map<string, CardStakeIn>()
  const stake = (viewerId: string) => {
    const had = out.get(viewerId) ?? {
      prediction: false,
      starters: 0,
      followed: false,
    }
    out.set(viewerId, had)
    return had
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
          s.any(predictionLegs.gameId, [game.id]),
          eq(predictions.status, 'open'),
          inArray(predictions.viewerId, part),
        ),
      ))
      stake(r.viewerId).prediction = true
  for (const part of wanting('fantasy')) {
    const starting = (
      await db
        .select({
          viewerId: fantasyLeagues.viewerId,
          player: {
            leagueRowId: fantasyPlayers.leagueRowId,
            playerId: fantasyPlayers.playerId,
          },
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
        .where(
          and(
            inArray(fantasyLeagues.viewerId, part),
            eq(fantasyLeagues.enabled, true),
          ),
        )
    ).map((row) => ({
      viewerId: row.viewerId,
      playerId: s.open(fantasyPlayers, row.player).playerId,
    }))
    const ids = [...new Set(starting.flatMap((p) => p.playerId ?? []))]
    if (ids.length === 0) continue
    const inGame = new Set(
      (
        await db
          .select({ id: players.id })
          .from(players)
          .where(
            and(inJson(players.id, ids), inArray(players.teamId, game.teamIds)),
          )
      ).map((p) => p.id),
    )
    for (const viewerId of part) {
      const theirs = new Set(
        starting.flatMap((p) =>
          p.viewerId === viewerId && p.playerId && inGame.has(p.playerId)
            ? [p.playerId]
            : [],
        ),
      )
      if (theirs.size > 0) stake(viewerId).starters = theirs.size
    }
  }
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
