/**
 * Reactions' reads as plain functions, shared by the web app's server
 * functions (./server.ts) and `/api/v1` (docs/adr/0013): an item's tally
 * for a Viewer, a Sports Day's or a Game's, a page of items with theirs,
 * and the Viewer's own Reactions. Server only.
 */

import { aliasedTable, and, eq, inArray } from 'drizzle-orm'
import { z } from 'zod'
import { tally } from './model'
import type { SQL } from 'drizzle-orm'
import type { ItemReactions, Reaction } from './model'
import type { myReactionsSchema } from '@/lib/api/schemas'
import type { Database } from '@/lib/db'
import type { ViewerContext } from '@/lib/viewer/context'
import { teamColors } from '@/lib/brand/teamColors'
import {
  MAX_CURSOR,
  REACTION_ORDER,
  afterCursor,
  cursorAfter,
  newestFirst,
} from '@/lib/db/pageCursor'
import { games, reactions, teams, timelineItems } from '@/lib/db/schema'
import { inChunks } from '@/lib/kalshi/inChunks'
import { toTimelineItem } from '@/lib/live/rows'

/** No one has reacted. */
export const NO_REACTIONS: ItemReactions = { counts: [], mine: null }

/** Every Reaction on the items `where` picks, tallied for this Viewer. */
async function readTallies(
  db: Database,
  viewerId: string | null,
  where: SQL,
): Promise<Record<string, ItemReactions>> {
  const rows = await db
    .select({
      itemId: reactions.itemId,
      viewerId: reactions.viewerId,
      emoji: reactions.emoji,
    })
    .from(reactions)
    .innerJoin(timelineItems, eq(timelineItems.id, reactions.itemId))
    .where(where)
  return tally(rows, viewerId)
}

/** A Sports Day's tallies, by item id (items no one reacted to left out). */
export function readDayReactions(
  db: Database,
  viewerId: string | null,
  sportsDay: string,
): Promise<Record<string, ItemReactions>> {
  return readTallies(db, viewerId, eq(timelineItems.sportsDay, sportsDay))
}

/** One item's tally for this Viewer. */
export async function readItemReactions(
  db: Database,
  viewerId: string,
  itemId: string,
): Promise<ItemReactions> {
  const tallies = await readTallies(db, viewerId, eq(reactions.itemId, itemId))
  return tallies[itemId] ?? NO_REACTIONS
}

/**
 * These items, each with its `reactions` for this Viewer: one query per 80
 * items (D1 binds at most 100 parameters), or one for a whole Game.
 */
export async function withReactions<T extends { id: string }>(
  db: Database,
  viewerId: string | null,
  items: ReadonlyArray<T>,
  game?: string,
): Promise<Array<T & { reactions: ItemReactions }>> {
  if (items.length === 0) return []
  let tallies: Record<string, ItemReactions>
  if (game !== undefined) {
    tallies = await readTallies(db, viewerId, eq(timelineItems.gameId, game))
  } else {
    const parts = await inChunks(
      items.map((i) => i.id),
      async (part) => [
        await readTallies(db, viewerId, inArray(reactions.itemId, part)),
      ],
    )
    tallies = Object.assign({}, ...parts) as Record<string, ItemReactions>
  }
  return items.map((i) => ({ ...i, reactions: tallies[i.id] ?? NO_REACTIONS }))
}

/** A page (Timeline, Game Detail) with its items' Reactions. */
export async function withItemsReactions<
  TPage extends { items: ReadonlyArray<{ id: string }> },
>(
  db: Database,
  viewerId: string | null,
  page: TPage,
  game?: string,
): Promise<TPage> {
  return { ...page, items: await withReactions(db, viewerId, page.items, game) }
}

const PAGE_SIZE = 50

export const myReactionsInput = z.object({
  /** Cursor: the previous page's `nextBefore`. */
  before: z.string().max(MAX_CURSOR).optional(),
})

export type MyReactionsPage = z.output<typeof myReactionsSchema>
export type MyReaction = MyReactionsPage['reactions'][number]

/** The Viewer's own Reactions, newest first, with the Plays they're on. */
export async function readMyReactions(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  data: z.output<typeof myReactionsInput>,
): Promise<MyReactionsPage> {
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const rows = await db
    .select({
      emoji: reactions.emoji,
      reactedAt: reactions.createdAt,
      item: timelineItems,
      ranks: { away: games.awayRank, home: games.homeRank },
      away,
      home,
    })
    .from(reactions)
    .innerJoin(timelineItems, eq(timelineItems.id, reactions.itemId))
    .innerJoin(games, eq(games.id, timelineItems.gameId))
    .innerJoin(away, eq(away.id, timelineItems.awayTeamId))
    .innerJoin(home, eq(home.id, timelineItems.homeTeamId))
    .where(
      and(
        eq(reactions.viewerId, viewer.id),
        afterCursor(REACTION_ORDER, data.before),
      ),
    )
    .orderBy(...newestFirst(REACTION_ORDER))
    .limit(PAGE_SIZE + 1)
  const page = rows.slice(0, PAGE_SIZE)
  const last = page.at(-1)
  const ref = (t: typeof teams.$inferSelect, rank: number | null) => ({
    id: t.id,
    abbreviation: t.abbreviation,
    logoUrl: t.logoUrl,
    colors: teamColors(t.league, t.name),
    rank,
  })
  return {
    reactions: page.map((r) => ({
      item: toTimelineItem(
        r.item,
        ref(r.away, r.ranks.away),
        ref(r.home, r.ranks.home),
      ),
      emoji: r.emoji as Reaction,
      reactedAt: r.reactedAt,
    })),
    nextBefore:
      last && rows.length > PAGE_SIZE
        ? cursorAfter(last.reactedAt, last.item.id)
        : null,
  }
}
