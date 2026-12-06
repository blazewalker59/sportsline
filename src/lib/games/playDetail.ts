/**
 * Play Detail (CONTEXT.md) as a plain function of (Viewer, validated
 * input), so the server function (./server) and `/api/v1/plays/:id`
 * (src/lib/api/entityRoutes.ts) run the same code (docs/adr/0013). All
 * from D1. Server-only.
 */

import { and, eq, lte } from 'drizzle-orm'
import { z } from 'zod'
import { ID, asItem, loadGame } from './read'
import type { playDetailViewSchema } from '@/lib/api/entitySchemas'
import type { StatPlay } from '@/lib/leagues/mlb/stats'
import type { ViewerContext } from '@/lib/viewer/context'
import { playerCards } from '@/lib/players/cards'
import { formatLine, mlbLinesAsOf } from '@/lib/leagues/mlb/stats'
import { timelineItems } from '@/lib/db/schema'

export type PlayDetail = z.output<typeof playDetailViewSchema>

export const playDetailInput = z.object({ playId: ID })

/** A Play, its Game and its Involved Players' lines; null if unknown. */
export async function readPlayDetail(
  { db }: Pick<ViewerContext, 'db'>,
  data: z.output<typeof playDetailInput>,
): Promise<PlayDetail | null> {
  const row = await db
    .select()
    .from(timelineItems)
    .where(eq(timelineItems.id, data.playId))
    .get()
  if (!row) return null
  const game = await loadGame(db, row.gameId)
  if (!game) return null
  const item = asItem(row, game.summary)

  let lines = new Map<string, Array<string>>()
  if (row.league === 'mlb' && row.kind === 'play') {
    const earlier = await db
      .select({
        sequence: timelineItems.sequence,
        playType: timelineItems.playType,
        segmentLabel: timelineItems.segmentLabel,
        awayScore: timelineItems.awayScore,
        homeScore: timelineItems.homeScore,
        players: timelineItems.players,
        detail: timelineItems.detail,
      })
      .from(timelineItems)
      .where(
        and(
          eq(timelineItems.gameId, row.gameId),
          eq(timelineItems.kind, 'play'),
          lte(timelineItems.sequence, row.sequence),
        ),
      )
    const statPlays: Array<StatPlay> = earlier.map((p) => ({
      sequence: p.sequence,
      playType: p.playType,
      segmentLabel: p.segmentLabel,
      score: { away: p.awayScore, home: p.homeScore },
      players: p.players,
      plateAppearance: isPlateAppearance(p.detail),
      detail: p.detail ?? null,
    }))
    lines = new Map(
      row.players.map((p) => [
        p.id,
        mlbLinesAsOf(statPlays, p.id, row.sequence).map(formatLine),
      ]),
    )
  }
  const cards = await playerCards(
    db,
    row.players.map((p) => p.id),
  )
  return {
    item,
    game: game.summary,
    players: row.players.map((player) => ({
      player,
      lines: lines.get(player.id) ?? [],
      headshotUrl: cards.get(player.id)?.headshotUrl ?? null,
      team: cards.get(player.id)?.team ?? null,
    })),
  }
}

/** MLB plate appearances carry their Pitches; in-PA actions don't. */
function isPlateAppearance(detail: unknown): boolean {
  return Boolean(
    detail &&
    typeof detail === 'object' &&
    Array.isArray((detail as { pitches?: unknown }).pitches),
  )
}
