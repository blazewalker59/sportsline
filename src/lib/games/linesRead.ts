/**
 * How each of these Games' scores went: enough to draw who led and by how
 * much on a tile, without the Games' Plays. For the iPhone's Games tab,
 * which holds only the newest page of the day's Plays. The same for every
 * Viewer. Server-only.
 */

import { and, asc, eq, inArray, isNull, notInArray, or, sql } from 'drizzle-orm'
import { z } from 'zod'
import type { gameLinesSchema } from '@/lib/api/schemas'
import type { ViewerContext } from '@/lib/viewer/context'
import { timelineItems } from '@/lib/db/schema'

/** As many Games as one answer has: more than a screen of tiles. */
export const LINES_AT_ONCE = 40

export const gameLinesInput = z
  .object({
    /** Game ids, comma-separated. */
    games: z
      .string()
      .max(6_000)
      .transform((s) => [...new Set(s.split(',').filter(Boolean))])
      .pipe(z.array(z.string().max(200)).min(1).max(LINES_AT_ONCE)),
  })
  .meta({ id: 'GameLinesInput' })

export type GameLines = z.output<typeof gameLinesSchema>

/**
 * Each Game's scores in Game order: the first and last Play that had each,
 * so a client can tell a quiet stretch from Plays that are missing, and how
 * many Plays each stands for, so it can tell a Source's slip from a score
 * many Plays agree on. Plays
 * taken back say nothing, nor do Milestones that aren't at a moment of play.
 */
export async function readGameLines(
  { db }: Pick<ViewerContext, 'db'>,
  data: z.output<typeof gameLinesInput>,
): Promise<GameLines> {
  const t = timelineItems
  const beside = (
    way: 'lag' | 'lead',
    score: typeof t.awayScore | typeof t.homeScore,
  ) =>
    sql<
      number | null
    >`${sql.raw(way)}(${score}) over (partition by ${t.gameId} order by ${t.sequence}, ${t.id})`
  const half = (way: 'lag' | 'lead') =>
    sql<
      string | null
    >`case when ${t.league} = 'mlb' then ${sql.raw(way)}(${t.segmentLabel}) over (partition by ${t.gameId} order by ${t.sequence}, ${t.id}) else ${t.segmentLabel} end`
  const read = db
    .select({
      gameId: t.gameId,
      league: t.league,
      sequence: t.sequence,
      id: t.id,
      label: t.segmentLabel,
      milestone: t.milestone,
      place:
        sql<number>`row_number() over (partition by ${t.gameId} order by ${t.sequence}, ${t.id})`.as(
          'place',
        ),
      away: t.awayScore,
      home: t.homeScore,
      awayBefore: beside('lag', t.awayScore).as('away_before'),
      homeBefore: beside('lag', t.homeScore).as('home_before'),
      awayAfter: beside('lead', t.awayScore).as('away_after'),
      homeAfter: beside('lead', t.homeScore).as('home_after'),
      // Baseball has no clock: its Plays are placed by their half-inning.
      halfBefore: half('lag').as('half_before'),
      halfAfter: half('lead').as('half_after'),
    })
    .from(t)
    .where(
      and(
        inArray(t.gameId, data.games),
        eq(t.status, 'active'),
        inArray(t.kind, ['play', 'milestone']),
        or(
          isNull(t.milestone),
          notInArray(t.milestone, ['final', 'postponed', 'delay']),
        ),
      ),
    )
    .as('read')
  const rows = await db
    .select()
    .from(read)
    .where(
      sql`${read.awayBefore} is not ${read.away} or ${read.homeBefore} is not ${read.home} or ${read.awayAfter} is not ${read.away} or ${read.homeAfter} is not ${read.home} or ${read.halfBefore} is not ${read.label} or ${read.halfAfter} is not ${read.label}`,
    )
    .orderBy(asc(read.gameId), asc(read.sequence), asc(read.id))
  const lines = new Map<string, GameLines['games'][number]['scores']>()
  for (const [i, r] of rows.entries()) {
    // A segment's end keeps its segment's label; it's at the end of it.
    const label =
      r.milestone === 'segment_end' && r.league !== 'mlb'
        ? `End of ${r.label.split(' ')[0]}`
        : r.label
    const scores = lines.get(r.gameId) ?? []
    // The first of a stretch stands for all of it but the last.
    const next = rows[i + 1]
    const plays =
      next?.gameId === r.gameId &&
      next.away === r.away &&
      next.home === r.home &&
      (r.league !== 'mlb' || next.label === r.label)
        ? next.place - r.place
        : 1
    scores.push([r.sequence, label, r.away, r.home, plays])
    lines.set(r.gameId, scores)
  }
  return {
    games: data.games.flatMap((gameId) => {
      const scores = lines.get(gameId)
      return scores ? [{ gameId, scores }] : []
    }),
  }
}
