/**
 * A League's Standings (CONTEXT.md, "Standings"), its teams matched to
 * ours. Server-only.
 */

import { and, eq } from 'drizzle-orm'
import { z } from 'zod'
import type { standingsSchema } from '@/lib/api/entitySchemas'
import type { League } from '@/lib/model/types'
import type { ViewerContext } from '@/lib/viewer/context'
import { normalizeTeamName, teamColors } from '@/lib/brand/teamColors'
import { sourceIds, teams } from '@/lib/db/schema'
import { LEAGUES } from '@/lib/model/types'
import { reportError } from '@/lib/ops/errors'
import { fetchStandings, sourceFor } from '@/lib/sources'
import { TryAgain } from '@/lib/userError'

export type Standings = z.output<typeof standingsSchema>

export const standingsInput = z.object({ league: z.enum(LEAGUES) })

/** Read this recently they're shown again; after a failure, sooner. */
const FRESH_MS = 5 * 60_000
const FAILED_MS = 30_000

/**
 * Per isolate, as games/preview.ts keeps its previews: only what came back,
 * never the promise (a Worker can't await another request's I/O). The last
 * good answer outlives a failure.
 */
const kept = new Map<League, { until: number; standings: Standings | null }>()

export function clearStandings() {
  kept.clear()
}

async function readSource(
  db: ViewerContext['db'],
  league: League,
): Promise<Standings | null> {
  const [source, ours] = await Promise.all([
    fetchStandings(league),
    db
      .select({
        id: teams.id,
        name: teams.name,
        logoUrl: teams.logoUrl,
        sourceId: sourceIds.sourceId,
      })
      .from(teams)
      .leftJoin(
        sourceIds,
        and(
          eq(sourceIds.internalId, teams.id),
          eq(sourceIds.entity, 'team'),
          eq(sourceIds.source, sourceFor(league).source),
        ),
      )
      .where(eq(teams.league, league)),
  ])
  if (!source) return null
  // ESPN's id where ESPN is the Source; else (the NHL, MLB) the name.
  const espn = league !== 'nhl' && league !== 'mlb'
  const known = new Map(
    ours.map((t) => [espn ? t.sourceId : normalizeTeamName(t.name), t]),
  )
  return {
    league,
    season: source.season,
    views: source.views,
    teams: source.teams.map((t) => {
      const team = known.get(espn ? t.key : normalizeTeamName(t.name))
      return {
        ...t,
        teamId: team?.id ?? null,
        name: team?.name ?? t.name,
        logoUrl: team?.logoUrl ?? t.logoUrl,
        colors: teamColors(league, team?.name ?? t.name),
      }
    }),
  }
}

export async function readStandings(
  { db, env }: Pick<ViewerContext, 'db' | 'env'>,
  { league }: z.output<typeof standingsInput>,
  now = Date.now(),
): Promise<Standings> {
  let entry = kept.get(league)
  if (!entry || entry.until <= now) {
    const last = entry?.standings ?? null
    try {
      const standings = await readSource(db, league)
      entry = { until: now + FRESH_MS, standings: standings ?? last }
    } catch (error) {
      await reportError(env, 'source', error, { step: 'standings', league })
      entry = { until: now + FAILED_MS, standings: last }
    }
    kept.set(league, entry)
  }
  if (!entry.standings)
    throw new TryAgain('Couldn’t load the standings right now.')
  return entry.standings
}
