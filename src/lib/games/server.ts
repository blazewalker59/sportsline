/**
 * Drill-in reads (CONTEXT.md, "Game Detail", "Play Detail"), all from D1:
 * LiveGame keeps each Game's row, box score and Plays current.
 */

import { createServerFn } from '@tanstack/react-start'
import { and, eq, lte } from 'drizzle-orm'
import { z } from 'zod'
import { ID, asItem, gameDetailInput, loadGame, readGameDetail } from './read'
import type { GameDetail } from './read'
import type { StatPlay } from '@/lib/leagues/mlb/stats'
import type {
  GameSummary,
  TeamRef,
  TimelineItem,
  TimelinePlayer,
} from '@/lib/model/timeline'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { playerCards } from '@/lib/players/cards'
import { formatLine, mlbLinesAsOf } from '@/lib/leagues/mlb/stats'
import { timelineItems } from '@/lib/db/schema'
import { getCloudflareEnv, getDb } from '@/lib/db'

export type { GameDetail } from './read'

export interface PlayDetail {
  item: TimelineItem
  game: GameSummary
  /** Each Involved Player's in-Game stat lines as of this Play. */
  players: Array<{
    player: TimelinePlayer
    lines: Array<string>
    headshotUrl: string | null
    /** Their current Team (for the photo's badge), when known. */
    team: TeamRef | null
  }>
}

// The read itself lives in ./read, shared with /api/v1 (docs/adr/0013).
export const getGameDetail = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof gameDetailInput>) =>
    gameDetailInput.parse(data),
  )
  .handler(({ data, context: { db, viewer } }): Promise<GameDetail | null> =>
    readGameDetail({ db, env: getCloudflareEnv(), viewer }, data),
  )

export const getPlayDetail = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { playId: string }) => z.object({ playId: ID }).parse(data))
  .handler(async ({ data }): Promise<PlayDetail | null> => {
    const db = getDb()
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
  })

/** MLB plate appearances carry their Pitches; in-PA actions don't. */
function isPlateAppearance(detail: unknown): boolean {
  return Boolean(
    detail &&
    typeof detail === 'object' &&
    Array.isArray((detail as { pitches?: unknown }).pitches),
  )
}
