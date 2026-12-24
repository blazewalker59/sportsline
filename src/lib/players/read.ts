/**
 * A Player's page as plain functions of (Viewer, validated input), so the
 * server functions (./server, ./detail) and `/api/v1/players/:id`
 * (src/lib/api/entityRoutes.ts) run the same code (docs/adr/0013):
 *
 * - readPlayerPage: who they are and the Plays naming them, newest first.
 * - readPlayerDetail: their season, recent games and news from the Source,
 *   and their Team's Game now (or next) with their line in it.
 *
 * Server-only.
 */

import { aliasedTable, and, asc, eq, gte, inArray, lte, or } from 'drizzle-orm'
import { z } from 'zod'
import { teamRef } from './cards'
import type {
  playerDetailSchema,
  playerPageSchema,
} from '@/lib/api/entitySchemas'
import type { ViewerContext } from '@/lib/viewer/context'
import {
  games,
  itemPlayers,
  players,
  sourceIds,
  teams,
  timelineItems,
} from '@/lib/db/schema'
import {
  ITEM_ORDER,
  MAX_CURSOR,
  afterCursor,
  cursorAfter,
  newestFirst,
} from '@/lib/db/pageCursor'
import { toGameSummary, toTimelineItem } from '@/lib/live/rows'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'
import { sourceFor } from '@/lib/sources'
import { reportError } from '@/lib/ops/errors'

export type PlayerPage = z.output<typeof playerPageSchema>
export type PlayerProfile = PlayerPage['player']
export type PlayerDetail = z.output<typeof playerDetailSchema>
export type PlayerLine = PlayerDetail['line'][number]

const PAGE_SIZE = 50

const PLAYER_ID = z.string().min(1).max(200)

export const playerPageInput = z.object({
  playerId: PLAYER_ID,
  /** Cursor: the previous page's `nextBefore`. */
  before: z.string().max(MAX_CURSOR).optional(),
})

export const playerIdInput = z.object({ playerId: PLAYER_ID })

/** The Player and a page of the Plays naming them; null if unknown. */
export async function readPlayerPage(
  { db }: Pick<ViewerContext, 'db'>,
  data: z.output<typeof playerPageInput>,
): Promise<PlayerPage | null> {
  const row = await db
    .select({ player: players, team: teams })
    .from(players)
    .leftJoin(teams, eq(teams.id, players.teamId))
    .where(eq(players.id, data.playerId))
    .get()
  if (!row) return null

  const t = timelineItems
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const rows = await db
    .select({
      item: t,
      ranks: { away: games.awayRank, home: games.homeRank },
      away,
      home,
    })
    .from(t)
    .innerJoin(games, eq(games.id, t.gameId))
    .innerJoin(away, eq(away.id, t.awayTeamId))
    .innerJoin(home, eq(home.id, t.homeTeamId))
    .where(
      and(
        inArray(
          t.id,
          db
            .select({ id: itemPlayers.itemId })
            .from(itemPlayers)
            .where(eq(itemPlayers.playerId, data.playerId)),
        ),
        afterCursor(ITEM_ORDER, data.before),
      ),
    )
    .orderBy(...newestFirst(ITEM_ORDER))
    .limit(PAGE_SIZE + 1)
  const page = rows.slice(0, PAGE_SIZE)
  const last = page.at(-1)?.item

  return {
    player: {
      id: row.player.id,
      name: row.player.name,
      league: row.player.league,
      position: row.player.position,
      headshotUrl: row.player.headshotUrl,
      team: row.team ? teamRef(row.team) : null,
    },
    items: page.map((r) =>
      toTimelineItem(
        r.item,
        teamRef(r.away, r.ranks.away),
        teamRef(r.home, r.ranks.home),
      ),
    ),
    nextBefore:
      last && rows.length > PAGE_SIZE
        ? cursorAfter(last.occurredAt, last.sequence, last.id)
        : null,
  }
}

/** Their season from the Source and their Team's Game; null if unknown. */
export async function readPlayerDetail(
  { db, env }: Pick<ViewerContext, 'db' | 'env'>,
  data: z.output<typeof playerIdInput>,
): Promise<PlayerDetail | null> {
  const player = await db
    .select()
    .from(players)
    .where(eq(players.id, data.playerId))
    .get()
  if (!player) return null
  const adapter = sourceFor(player.league)

  const sourceIdOf = async (entity: 'player' | 'team', id: string) =>
    (
      await db
        .select({ sourceId: sourceIds.sourceId })
        .from(sourceIds)
        .where(
          and(
            eq(sourceIds.entity, entity),
            eq(sourceIds.source, adapter.source),
            eq(sourceIds.internalId, id),
          ),
        )
        .get()
    )?.sourceId ?? null

  const overview = async () => {
    const id = await sourceIdOf('player', player.id)
    if (!id) return null
    const team = player.teamId ? await sourceIdOf('team', player.teamId) : null
    try {
      return await adapter.playerOverview(id, team)
    } catch (error) {
      // The rest of the page stands without it.
      await reportError(env, 'source', error, {
        step: 'player-overview',
        playerId: player.id,
      })
      return null
    }
  }

  const current = async () => {
    if (!player.teamId) return null
    const today = sportsDayOf(new Date())
    const away = aliasedTable(teams, 'away')
    const home = aliasedTable(teams, 'home')
    const rows = await db
      .select({ game: games, away, home })
      .from(games)
      .innerJoin(away, eq(away.id, games.awayTeamId))
      .innerJoin(home, eq(home.id, games.homeTeamId))
      .where(
        and(
          or(
            eq(games.awayTeamId, player.teamId),
            eq(games.homeTeamId, player.teamId),
          ),
          gte(games.sportsDay, today),
          lte(games.sportsDay, shiftSportsDay(today, 10)),
        ),
      )
      .orderBy(asc(games.startsAt))
    const pick =
      rows.find(
        (r) => r.game.status === 'live' || r.game.status === 'delayed',
      ) ??
      rows.find((r) => r.game.status === 'scheduled') ??
      [...rows].reverse().find((r) => r.game.status === 'final')
    if (!pick) return null
    const line = (pick.game.box?.tables ?? []).flatMap((t) =>
      t.rows
        .filter((r) => r.player.id === player.id)
        .map((r) => ({
          title: t.title,
          columns: t.columns,
          values: r.values,
        })),
    )
    return {
      game: toGameSummary(pick.game, pick.away, pick.home),
      line,
    }
  }

  const [o, c] = await Promise.all([overview(), current()])
  // Some Sources name opponents in full ("Minnesota Twins"): abbreviate.
  if (o?.recent.some((g) => g.opponent.length > 4)) {
    const abbrevs = new Map(
      (
        await db
          .select({ name: teams.name, abbreviation: teams.abbreviation })
          .from(teams)
          .where(eq(teams.league, player.league))
      ).map((t) => [t.name, t.abbreviation]),
    )
    for (const g of o.recent) g.opponent = abbrevs.get(g.opponent) ?? g.opponent
  }
  return { overview: o, game: c?.game ?? null, line: c?.line ?? [] }
}
