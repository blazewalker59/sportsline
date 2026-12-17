/**
 * Stakes on the server (docs/adr/0013, "Stakes on the server"): what the
 * Viewer has riding on each item and Game, from their Fantasy Matchups and
 * open Predictions as D1 has them now, by the one rule in ./stakes. Pages,
 * catch-up, the day's Games and `/timeline/stakes` all carry it, so no
 * client indexes Predictions and Lineups itself. Server-only.
 */

import { z } from 'zod'
import { gameStakes, hasStakes, itemStakes, stakeIndex } from './stakes'
import { readItems } from './read'
import { viewerReads } from './viewerReads'
import type { StakeIndex } from './stakes'
import type { timelineStakesSchema } from '@/lib/api/schemas'
import type { ViewerContext } from '@/lib/viewer/context'
import type { Follow, GameSummary, TimelineItem } from '@/lib/model/timeline'
import type { ViewerReads } from './viewerReads'
import { followsGame } from '@/lib/model/timeline'
import { followEntries } from '@/lib/viewer/read'
import { readPredictions } from '@/lib/kalshi/read'

type Reader = Pick<ViewerContext, 'db' | 'viewer'>

/**
 * The Viewer's Stakes as the web read them from its own lists: Matchups
 * only once a Fantasy provider is linked, open Predictions only once
 * Kalshi is. `reads` shares the Viewer's connection and league reads with
 * the rest of one read (./viewerReads); by default this reads its own.
 */
export async function readStakeIndex(
  reader: Reader,
  reads: ViewerReads = viewerReads(reader),
): Promise<StakeIndex> {
  const [kalshi, espn, sleeper] = await Promise.all([
    reads.kalshi(),
    reads.espn(),
    reads.sleeper(),
  ])
  const [leagues, predictions] = await Promise.all([
    espn || sleeper ? reads.fantasyLeagues() : [],
    kalshi ? readPredictions(reader, { openOnly: true }) : [],
  ])
  return stakeIndex(leagues, predictions)
}

/** Items with what each did for the Viewer (null: nothing). */
export function withItemStakes<
  T extends Pick<TimelineItem, 'kind' | 'players'>,
>(
  items: ReadonlyArray<T>,
  index: StakeIndex,
): Array<T & { stakes: TimelineItem['stakes'] }> {
  return items.map((item) => ({ ...item, stakes: itemStakes(item, index) }))
}

/** Games with what the Viewer has riding on each (Follows, Legs, Starters). */
export function withGameStakes(
  games: ReadonlyArray<GameSummary>,
  index: StakeIndex,
  viewerFollows: ReadonlyArray<Follow>,
): Array<GameSummary> {
  return games.map((game) => ({
    ...game,
    stakes: gameStakes(game, index, (g) => followsGame(g, viewerFollows)),
  }))
}

/** The Viewer's own Follows, as a Game's `following` mark reads them. */
export async function viewerFollowsOf({
  db,
  viewer,
}: Reader): Promise<Array<Follow>> {
  return (await followEntries(db, viewer.id)).map((f) => f.follow)
}

/** Games for this Viewer: each with its `stakes`. */
export async function withViewerGameStakes(
  reader: Reader,
  games: ReadonlyArray<GameSummary>,
): Promise<Array<GameSummary>> {
  if (games.length === 0) return []
  const [index, follows] = await Promise.all([
    readStakeIndex(reader),
    viewerFollowsOf(reader),
  ])
  return withGameStakes(games, index, follows)
}

export const timelineStakesInput = z
  .object({
    /** Item ids, comma-separated: the `/live` upserts to tag. */
    items: z
      .string()
      .max(4_000)
      .transform((s) => [...new Set(s.split(',').filter(Boolean))])
      .pipe(z.array(z.string().max(120)).min(1).max(100)),
  })
  .meta({ id: 'TimelineStakesInput' })

export type TimelineStakes = z.output<typeof timelineStakesSchema>

/** What these items did for the Viewer (for `/live` upserts). */
export async function readTimelineStakes(
  reader: Reader,
  data: z.output<typeof timelineStakesInput>,
): Promise<TimelineStakes> {
  const [index, items] = await Promise.all([
    readStakeIndex(reader),
    readItems(reader.db, data.items),
  ])
  return {
    hasStakes: hasStakes(index),
    items: items.map((item) => ({
      id: item.id,
      stakes: itemStakes(item, index),
    })),
  }
}
