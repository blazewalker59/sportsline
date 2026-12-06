/**
 * The Timeline's reads as plain functions of (Viewer, validated input), so
 * the server functions (./server) and the `/api/v1` routes
 * (src/lib/api/v1.ts) run the same code (docs/adr/0013). Server-only.
 */

import { aliasedTable, and, desc, eq, lt } from 'drizzle-orm'
import { z } from 'zod'
import { coverageWhere } from './coverage'
import type { ViewerContext } from '@/lib/viewer/context'
import type { GameSummary, TeamRef, TimelineItem } from '@/lib/model/timeline'
import type { League } from '@/lib/model/types'
import { teamColors } from '@/lib/brand/teamColors'
import { games, teams, timelineItems } from '@/lib/db/schema'
import { sportsDayOf } from '@/lib/model/sportsDay'
import { followsFromParam } from '@/lib/model/timeline'
import { toGameSummary, toTimelineItem } from '@/lib/live/rows'

const PAGE_SIZE = 100
export const SPORTS_DAY = z.string().regex(/^\d{4}-\d{2}-\d{2}$/)

export const timelineInput = z.object({
  sportsDay: SPORTS_DAY.optional(),
  follows: z.string().max(20_000),
  includeRoutine: z.boolean().optional(),
  /** Cursor: load items strictly older than this occurredAt. */
  before: z.string().optional(),
})

export const gamesInput = z.object({ sportsDay: SPORTS_DAY.optional() })

export interface TimelinePage {
  sportsDay: string
  items: Array<TimelineItem>
  /** Pass as `before` for the next page; null at the end. */
  nextBefore: string | null
}

/** One page of a Sports Day's Timeline for these Follows, newest first. */
export async function readTimeline(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  data: z.output<typeof timelineInput>,
): Promise<TimelinePage> {
  const sportsDay = data.sportsDay ?? sportsDayOf(new Date())
  const covered = coverageWhere(followsFromParam(data.follows), {
    includeRoutine: data.includeRoutine,
    viewerId: viewer.id,
  })
  if (!covered) return { sportsDay, items: [], nextBefore: null }

  const t = timelineItems
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const rows = await db
    .select({
      item: t,
      ranks: { away: games.awayRank, home: games.homeRank },
      conferences: {
        away: games.awayConference,
        home: games.homeConference,
      },
      away: {
        id: away.id,
        abbreviation: away.abbreviation,
        logoUrl: away.logoUrl,
        name: away.name,
        league: away.league,
      },
      home: {
        id: home.id,
        abbreviation: home.abbreviation,
        logoUrl: home.logoUrl,
        name: home.name,
        league: home.league,
      },
    })
    .from(t)
    .innerJoin(games, eq(games.id, t.gameId))
    .innerJoin(away, eq(away.id, t.awayTeamId))
    .innerJoin(home, eq(home.id, t.homeTeamId))
    .where(
      and(
        eq(t.sportsDay, sportsDay),
        covered,
        data.before ? lt(t.occurredAt, data.before) : undefined,
      ),
    )
    .orderBy(desc(t.occurredAt), desc(t.sequence))
    .limit(PAGE_SIZE + 1)

  const page = rows.slice(0, PAGE_SIZE)
  return {
    sportsDay,
    items: page.map((r) =>
      toTimelineItem(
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
      ),
    ),
    nextBefore:
      rows.length > PAGE_SIZE ? (page.at(-1)?.item.occurredAt ?? null) : null,
  }
}

/** Every Game on a Sports Day, by start time. */
export async function readGames(
  { db }: Pick<ViewerContext, 'db'>,
  data: z.output<typeof gamesInput>,
): Promise<Array<GameSummary>> {
  const sportsDay = data.sportsDay ?? sportsDayOf(new Date())
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const rows = await db
    .select({ game: games, away, home })
    .from(games)
    .innerJoin(away, eq(away.id, games.awayTeamId))
    .innerJoin(home, eq(home.id, games.homeTeamId))
    .where(eq(games.sportsDay, sportsDay))
    .orderBy(games.startsAt)
  return rows.map((r) => toGameSummary(r.game, r.away, r.home))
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
