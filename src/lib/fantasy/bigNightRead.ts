/**
 * A Viewer's Big night cards (CONTEXT.md, "Big night"), as stored, with
 * their Games and box scores as they stand now; and dismissing one.
 * Shared by the web's server functions (./server.ts) and `/api/v1`
 * (docs/adr/0013). Nothing here calls ESPN. Server only.
 */

import { and, eq, gt, gte, inArray, isNull } from 'drizzle-orm'
import { z } from 'zod'
import { CARDS_A_NIGHT, figuresOf, linesOf, sportsOn } from './bigNight'
import type { BigNightSport } from './bigNight'
import type { bigNightSchema } from '@/lib/api/schemas'
import type { ViewerContext } from '@/lib/viewer/context'
import {
  espnAccounts,
  fantasyBigNights,
  fantasyLeagues,
  fantasyMoves,
  games,
} from '@/lib/db/schema'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'
import { startOfDay } from '@/lib/time/format'
import { sealer } from '@/lib/sealed/keys'
import { readGameSummaries } from '@/lib/timeline/read'
import { UserError } from '@/lib/userError'

export type BigNightView = z.output<typeof bigNightSchema>

export const bigNightIdInput = z.string().min(1).max(600)

/** ESPN hasn't said they're available for this long: no card. */
export const UNCHECKED_MS = 10 * 60_000

/** A card stays until noon Eastern the day after its night. */
export function cardUntil(sportsDay: string): Date {
  const next = startOfDay(shiftSportsDay(sportsDay, 1), 'America/New_York')
  return new Date(next.getTime() + 12 * 3_600_000)
}

export async function readBigNights(
  { db, env, viewer }: Pick<ViewerContext, 'db' | 'env' | 'viewer'>,
  now = new Date(),
): Promise<Array<BigNightView>> {
  const on = sportsOn(env.BIG_NIGHT_SPORTS)
  if (on.size === 0) return []
  const s = await sealer(db, viewer.id)
  const rows = await db
    .select({
      card: fantasyBigNights,
      league: {
        id: fantasyLeagues.id,
        name: fantasyLeagues.name,
        sport: fantasyLeagues.sport,
      },
    })
    .from(fantasyBigNights)
    .innerJoin(
      fantasyLeagues,
      eq(fantasyLeagues.id, fantasyBigNights.leagueRowId),
    )
    // Roster moves turned off since: there's nothing to do about it.
    .innerJoin(
      espnAccounts,
      and(
        eq(espnAccounts.viewerId, fantasyBigNights.viewerId),
        eq(espnAccounts.movesEnabled, true),
      ),
    )
    .where(
      and(
        eq(fantasyBigNights.viewerId, viewer.id),
        eq(fantasyLeagues.enabled, true),
        gte(fantasyBigNights.sportsDay, shiftSportsDay(sportsDayOf(now), -1)),
        gt(
          fantasyBigNights.checkedAt,
          new Date(now.getTime() - UNCHECKED_MS).toISOString(),
        ),
        isNull(fantasyBigNights.goneAt),
        isNull(fantasyBigNights.dismissedAt),
      ),
    )
    .orderBy(fantasyBigNights.foundAt)
  const up = rows
    .filter(
      (r) =>
        (on as Set<string>).has(r.league.sport) &&
        now < cardUntil(r.card.sportsDay),
    )
    .map(({ card, league }) => ({
      card: s.open(fantasyBigNights, card),
      league: s.open(fantasyLeagues, league).name,
      sport: league.sport,
    }))
  if (up.length === 0) return []

  const gameIds = [...new Set(up.map((r) => r.card.gameId))]
  const [asked, summaries, boxes] = await Promise.all([
    db
      .select({
        id: fantasyMoves.id,
        viewerId: fantasyMoves.viewerId,
        leagueRowId: fantasyMoves.leagueRowId,
        add: fantasyMoves.add,
        createdAt: fantasyMoves.createdAt,
      })
      .from(fantasyMoves)
      .where(
        and(
          eq(fantasyMoves.viewerId, viewer.id),
          inArray(fantasyMoves.status, [
            'sending',
            'unknown',
            'pending',
            'done',
          ]),
        ),
      ),
    readGameSummaries(db, gameIds),
    db
      .select({ id: games.id, box: games.box })
      .from(games)
      .where(inArray(games.id, gameIds)),
  ])
  const moves = s.opened(fantasyMoves, asked)
  const gameOf = new Map(summaries.map((g) => [g.id, g]))
  const boxOf = new Map(boxes.map((g) => [g.id, g.box]))
  return (
    up
      .flatMap(({ card, league, sport }): Array<BigNightView> => {
        // Already asked for: the Roster moves list has it from here.
        if (
          moves.some(
            (m) =>
              m.leagueRowId === card.leagueRowId &&
              m.add?.espnId === card.espnId &&
              m.createdAt > card.foundAt,
          )
        )
          return []
        const game = gameOf.get(card.gameId)
        const box = boxOf.get(card.gameId)
        const line =
          box &&
          linesOf(sport as BigNightSport, box).find(
            (l) => l.playerId === card.playerId,
          )?.line
        if (!game || !line) return []
        return [
          {
            id: card.id,
            leagueId: card.leagueRowId,
            leagueName: league,
            sport,
            player: card.player,
            game,
            figures: figuresOf(sport as BigNightSport, line, card.night),
          },
        ]
      })
      // Last night's give way to tonight's.
      .sort((a, b) => b.game.sportsDay.localeCompare(a.game.sportsDay))
      .slice(0, CARDS_A_NIGHT)
  )
}

/** Hide a card, and its Player in that league for a week. */
export async function dismissBigNight(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  id: string,
  now = new Date(),
): Promise<{ id: string }> {
  const s = await sealer(db, viewer.id)
  const mine = and(
    s.is(fantasyBigNights.id, id),
    eq(fantasyBigNights.viewerId, viewer.id),
  )
  const row = await db
    .select({ id: fantasyBigNights.id })
    .from(fantasyBigNights)
    .where(mine)
    .get()
  if (!row) throw new UserError('No such card', 404)
  await db
    .update(fantasyBigNights)
    .set({ dismissedAt: now.toISOString() })
    .where(and(mine, isNull(fantasyBigNights.dismissedAt)))
  return { id }
}
