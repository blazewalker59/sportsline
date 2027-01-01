/**
 * The Timeline's reads as plain functions of (Viewer, validated input), so
 * the server functions (./server) and the `/api/v1` routes
 * (src/lib/api/v1.ts) run the same code (docs/adr/0013). Server-only.
 */

import { aliasedTable, and, eq, inArray } from 'drizzle-orm'
import { z } from 'zod'
import { coverageWhere, readStarters } from './coverage'
import { resolveScope } from './scopes'
import { currentCursor } from './cursor'
import { viewerReads } from './viewerReads'
import { hasOutlook, hasStakes } from './stakes'
import {
  readStakeIndex,
  withItemStakes,
  withViewerGameStakes,
} from './stakesRead'
import type { timelinePageSchema } from '@/lib/api/schemas'
import type { ViewerContext } from '@/lib/viewer/context'
import type { Database } from '@/lib/db'
import type { GameSummary, TeamRef, TimelineItem } from '@/lib/model/timeline'
import type { League } from '@/lib/model/types'
import { teamColors } from '@/lib/brand/teamColors'
import {
  ITEM_ORDER,
  MAX_CURSOR,
  afterCursor,
  cursorAfter,
  newestFirst,
} from '@/lib/db/pageCursor'
import { games, teams, timelineItems } from '@/lib/db/schema'
import { sportsDayOf } from '@/lib/model/sportsDay'
import { followsToParam } from '@/lib/model/timeline'
import { parseTimelineScope, timelineScopeParam } from '@/lib/model/scope'
import { toGameSummary, toTimelineItem } from '@/lib/live/rows'
import { GAME_SUMMARY_COLUMNS } from '@/lib/live/summaryColumns'
import { inChunks } from '@/lib/kalshi/inChunks'
import { withItemsReactions } from '@/lib/reactions/read'
import { compareStarts } from '@/lib/time/instant'

const PAGE_SIZE = 100
export const SPORTS_DAY = z.string().regex(/^\d{4}-\d{2}-\d{2}$/)

export const timelineInput = z.object({
  sportsDay: SPORTS_DAY.optional(),
  /**
   * A Scope, turned into Follows here from what's known of the Viewer:
   * `all`, `following`, `predictions`, `fantasy`, `league:<league>`,
   * `game:<gameId>`, `prediction:<id>` or `matchup:<leagueId>`
   * (src/lib/timeline/scopes.ts).
   */
  scope: z
    .string()
    .max(220)
    .refine((s) => parseTimelineScope(s) !== undefined, 'Unknown scope'),
  includeRoutine: z.boolean().optional(),
  /** Cursor: the previous page's `nextBefore`. */
  before: z.string().max(MAX_CURSOR).optional(),
})

export const gamesInput = z.object({ sportsDay: SPORTS_DAY.optional() })

export type TimelinePage = z.output<typeof timelinePageSchema>

/**
 * One page of a Sports Day's Timeline for a Scope, newest first. `withReactions` puts each item's tally on it, for
 * `/api/v1` clients; the web leaves it off, since it reads a whole Sports
 * Day's tallies at once (and polls them) through `getReactions`, so tallies
 * on the page would cost a query per 80 items that nothing reads.
 */
export async function readTimeline(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  data: z.output<typeof timelineInput>,
  { withReactions = false }: { withReactions?: boolean } = {},
): Promise<TimelinePage> {
  const sportsDay = data.sportsDay ?? sportsDayOf(new Date())
  const scope = parseTimelineScope(data.scope)!
  // The Scope and the Stakes read some of the same rows: once each here.
  const reads = viewerReads({ db, viewer })
  // The cursor first: every change up to it is committed, so in the page.
  const [cursor, { follows, setup }, stakes, starters] = await Promise.all([
    currentCursor(db),
    resolveScope({ db, viewer }, scope, reads),
    readStakeIndex({ db, viewer }, reads),
    scope === 'fantasy' ? readStarters(db, viewer.id) : null,
  ])
  const read = {
    sportsDay,
    follows: followsToParam(follows),
    scope: timelineScopeParam(scope),
    setup,
    cursor,
    hasStakes: hasStakes(stakes),
    hasOutlook: hasOutlook(stakes),
  }
  const covered = coverageWhere(follows, {
    includeRoutine: data.includeRoutine,
    starters,
  })
  if (!covered) return { ...read, items: [], nextBefore: null }

  const t = timelineItems
  const rows = await itemRows(db)
    .where(
      and(
        eq(t.sportsDay, sportsDay),
        covered,
        afterCursor(ITEM_ORDER, data.before),
      ),
    )
    .orderBy(...newestFirst(ITEM_ORDER))
    .limit(PAGE_SIZE + 1)

  const page = rows.slice(0, PAGE_SIZE)
  const last = page.at(-1)?.item
  const result: TimelinePage = {
    ...read,
    items: withItemStakes(page.map(toItem), stakes),
    nextBefore:
      last && rows.length > PAGE_SIZE
        ? cursorAfter(last.occurredAt, last.sequence, last.id)
        : null,
  }
  return withReactions ? withItemsReactions(db, viewer.id, result) : result
}

/** Items with their Teams (colors, and their Game's ranks): add a where. */
function itemRows(db: Database) {
  const t = timelineItems
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const team = (x: typeof away) => ({
    id: x.id,
    abbreviation: x.abbreviation,
    logoUrl: x.logoUrl,
    name: x.name,
    league: x.league,
  })
  return db
    .select({
      item: t,
      ranks: { away: games.awayRank, home: games.homeRank },
      conferences: {
        away: games.awayConference,
        home: games.homeConference,
      },
      away: team(away),
      home: team(home),
    })
    .from(t)
    .innerJoin(games, eq(games.id, t.gameId))
    .innerJoin(away, eq(away.id, t.awayTeamId))
    .innerJoin(home, eq(home.id, t.homeTeamId))
}

type ItemJoin = Awaited<ReturnType<typeof itemRows>>[number]

function toItem(r: ItemJoin): TimelineItem {
  return toTimelineItem(
    r.item,
    {
      ...withColors(r.away),
      rank: r.ranks.away,
      conference: r.conferences.away,
    },
    {
      ...withColors(r.home),
      rank: r.ranks.home,
      conference: r.conferences.home,
    },
  )
}

/** These items as Viewers receive them (any missing are left out). */
export async function readItems(
  db: Database,
  ids: ReadonlyArray<string>,
): Promise<Array<TimelineItem>> {
  const rows = await inChunks([...ids], (part) =>
    itemRows(db).where(inArray(timelineItems.id, part)),
  )
  return rows.map(toItem)
}

/** These Games as Viewers receive them (any missing are left out). */
export async function readGameSummaries(
  db: Database,
  ids: ReadonlyArray<string>,
): Promise<Array<GameSummary>> {
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const rows = await inChunks([...ids], (part) =>
    db
      .select({ game: GAME_SUMMARY_COLUMNS, away, home })
      .from(games)
      .innerJoin(away, eq(away.id, games.awayTeamId))
      .innerJoin(home, eq(home.id, games.homeTeamId))
      .where(inArray(games.id, part)),
  )
  return rows.map((r) => toGameSummary(r.game, r.away, r.home))
}

/**
 * Every Game on a Sports Day, by start time, each with what the Viewer
 * has riding on it (`stakes`).
 */
export async function readGames(
  reader: Pick<ViewerContext, 'db' | 'viewer'>,
  data: z.output<typeof gamesInput>,
): Promise<Array<GameSummary>> {
  return withViewerGameStakes(reader, await readDayGames(reader, data))
}

/** Every Game on a Sports Day, by start time, as anyone sees them. */
export async function readDayGames(
  { db }: Pick<ViewerContext, 'db'>,
  data: z.output<typeof gamesInput>,
): Promise<Array<GameSummary>> {
  const sportsDay = data.sportsDay ?? sportsDayOf(new Date())
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const rows = await db
    .select({ game: GAME_SUMMARY_COLUMNS, away, home })
    .from(games)
    .innerJoin(away, eq(away.id, games.awayTeamId))
    .innerJoin(home, eq(home.id, games.homeTeamId))
    .where(eq(games.sportsDay, sportsDay))
    .orderBy(games.startsAt, games.id)
  // By time, not text: older rows may store a start in another form.
  return rows
    .map((r) => toGameSummary(r.game, r.away, r.home))
    .sort((a, b) => compareStarts(a.startsAt, b.startsAt))
}

function withColors(t: {
  id: string
  abbreviation: string
  logoUrl: string | null
  name: string
  league: League
}): TeamRef {
  return {
    id: t.id,
    abbreviation: t.abbreviation,
    logoUrl: t.logoUrl,
    colors: teamColors(t.league, t.name),
  }
}
