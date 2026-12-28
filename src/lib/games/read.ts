/**
 * Game Detail (CONTEXT.md) as a plain function of (Viewer, validated
 * input), so the server function (./server) and `/api/v1/games/:id`
 * (src/lib/api/v1.ts) run the same code (docs/adr/0013). Server-only.
 */

import { aliasedTable, asc, eq } from 'drizzle-orm'
import { z } from 'zod'
import { readGameKalshi } from './kalshi'
import { readGamePreview } from './preview'
import type { gameDetailSchema } from '@/lib/api/schemas'
import type { Database } from '@/lib/db'
import type { ItemRow } from '@/lib/live/rows'
import type { GameSummary, TimelineItem } from '@/lib/model/timeline'
import type { ViewerContext } from '@/lib/viewer/context'
import { toGameSummary, toTimelineItem } from '@/lib/live/rows'
import { games, teams, timelineItems } from '@/lib/db/schema'
import { withItemsReactions } from '@/lib/reactions/read'

export type GameDetail = z.output<typeof gameDetailSchema>

export const ID = z.string().min(1).max(200)

export const gameDetailInput = z.object({ gameId: ID })

export async function loadGame(db: Database, gameId: string) {
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const row = await db
    .select({ game: games, away, home })
    .from(games)
    .innerJoin(away, eq(away.id, games.awayTeamId))
    .innerJoin(home, eq(home.id, games.homeTeamId))
    .where(eq(games.id, gameId))
    .get()
  if (!row) return null
  return {
    summary: toGameSummary(row.game, row.away, row.home),
    box: row.game.box ?? null,
  }
}

export function asItem(row: ItemRow, game: GameSummary): TimelineItem {
  return toTimelineItem(row, game.awayTeam, game.homeTeam)
}

/** One Game's scoreboard, box score and every item; null if unknown. */
export async function readGameDetail(
  { db, env, viewer }: Pick<ViewerContext, 'db' | 'env' | 'viewer'>,
  data: z.output<typeof gameDetailInput>,
): Promise<GameDetail | null> {
  let game = await loadGame(db, data.gameId)
  if (!game) return null
  // A finished Game with no box score (it ended before box scores were
  // stored, or its Source omitted it): ask its LiveGame to read it. The
  // LiveGame throttles these (every page view asks) and skips one while
  // its own alarm is due; only a refresh that polled is worth a reload.
  if (!game.box && game.summary.status === 'final') {
    const refreshed = await env.LIVE_GAME.get(
      env.LIVE_GAME.idFromName(data.gameId),
    )
      .refresh()
      .catch(() => false)
    if (refreshed) game = (await loadGame(db, data.gameId)) ?? game
  }
  const summary = game.summary
  const [rows, preview, kalshi] = await Promise.all([
    db
      .select()
      .from(timelineItems)
      .where(eq(timelineItems.gameId, data.gameId))
      .orderBy(asc(timelineItems.sequence)),
    summary.status === 'scheduled'
      ? readGamePreview({ db, env }, summary)
      : null,
    ['scheduled', 'live', 'delayed'].includes(summary.status)
      ? readGameKalshi({ db, env }, summary)
      : null,
  ])
  return withItemsReactions(
    db,
    viewer.id,
    {
      game: summary,
      box: game.box,
      items: rows.map((r) => asItem(r, summary)),
      ...(preview && { preview }),
      ...(kalshi && { kalshi }),
    },
    data.gameId,
  )
}
