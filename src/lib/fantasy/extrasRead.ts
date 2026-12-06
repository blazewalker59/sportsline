/**
 * A Fantasy league's extras as plain functions of (Viewer, input): the
 * Matchup race, a category Matchup's other days, another Matchup in full,
 * the league's Activity, What-if and History, and Who Has?. Shared by the
 * web's server functions (./server) and `/api/v1` (src/lib/api/v1Extras.ts),
 * so both run the same reads with the same validation (docs/adr/0013).
 * Server only.
 *
 * Each league read answers `undefined` when the league isn't one of the
 * Viewer's (the web shows that as null, the API as a 404); a read from
 * ESPN or Sleeper that fails is reported and refused in words to show.
 */

import { and, asc, eq, gte, isNull, sql } from 'drizzle-orm'
import { z } from 'zod'
import { readActivity, readDay, readLeagueMatchup } from './sync'
import {
  readActivity as readSleeperActivity,
  readLeagueMatchup as readSleeperLeagueMatchup,
} from './sleeper/sync'
import { WHO_HAS_FOR_MS } from './whoHas'
import { readWhatIf } from './whatIfRead'
import { readHistory } from './historyRead'
import type {
  whoHasAnswerSchema,
  whoHasRecordSchema,
  whoHasSchema,
  whoHasViewSchema,
} from '@/lib/api/schemasExtras'
import type { MatchupDay, MatchupView } from './matchup'
import type { RacePoint } from './race'
import type { LeagueActivity } from './activity'
import type { LeagueWhatIf } from './whatIfRead'
import type { LeagueHistory } from './history'
import type { Database } from '@/lib/db'
import type { ViewerContext } from '@/lib/viewer/context'
import { fantasyLeagues, fantasyScorePoints, whoHas } from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'
import { UserError } from '@/lib/userError'

export type WhoHasView = z.output<typeof whoHasViewSchema>
export type WhoHasRecord = z.output<typeof whoHasRecordSchema>

type LeagueRow = typeof fantasyLeagues.$inferSelect

/** A league row id, as the web and the API send it. */
export const leagueIdInput = z.string().max(300)

/** One day of a category Matchup: the Viewer's, or another's (its left team). */
export const matchupDayInput = z.object({
  scoringPeriod: z.number().int().min(0).max(400),
  teamId: z.number().int().optional(),
})

/** Another Matchup in the league, by its left team. */
export const leagueMatchupInput = z.object({ teamId: z.number().int() })

/** A Who Has? answer: the team guessed, or null to pass. */
export const whoHasAnswerInput = z.object({
  teamId: z.number().int().nullable(),
})
export const whoHasIdInput = z.string().min(1).max(400)

/** One of the Viewer's leagues, by its row id. */
export function viewerLeagueRow(
  db: Database,
  viewerId: string,
  leagueId: string,
): Promise<LeagueRow | undefined> {
  if (leagueId.length > 300) return Promise.resolve(undefined)
  return db
    .select()
    .from(fantasyLeagues)
    .where(
      and(
        eq(fantasyLeagues.id, leagueId),
        eq(fantasyLeagues.viewerId, viewerId),
      ),
    )
    .get()
}

const providerName = (row: LeagueRow) =>
  row.provider === 'sleeper' ? 'Sleeper' : 'ESPN'

/** A provider read, its failure reported and said in words. */
async function fromProvider<T>(
  { env, viewer }: Pick<ViewerContext, 'env' | 'viewer'>,
  row: LeagueRow,
  step: string,
  failed: string,
  read: () => Promise<T>,
  extra: Record<string, unknown> = {},
): Promise<T> {
  try {
    return await read()
  } catch (error) {
    await reportError(env, row.provider, error, {
      viewerId: viewer.id,
      step,
      ...extra,
    })
    throw new UserError(failed)
  }
}

/** The race on a Matchup sheet: this period's score points, oldest first. */
export async function readMatchupRace(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  leagueId: string,
): Promise<Array<RacePoint> | undefined> {
  const row = await viewerLeagueRow(db, viewer.id, leagueId)
  if (!row) return undefined
  // Only its current period.
  const period = row.matchup?.matchupPeriod
  if (period === undefined) return []
  return db
    .select({
      at: fantasyScorePoints.at,
      mine: fantasyScorePoints.mine,
      opponent: fantasyScorePoints.opponent,
    })
    .from(fantasyScorePoints)
    .where(
      and(
        eq(fantasyScorePoints.leagueRowId, row.id),
        eq(fantasyScorePoints.matchupPeriod, period),
      ),
    )
    .orderBy(asc(fantasyScorePoints.at))
}

/** Another day of a category Matchup (ESPN), for stepping through its days. */
export async function readMatchupDay(
  ctx: ViewerContext,
  leagueId: string,
  input: z.output<typeof matchupDayInput>,
): Promise<MatchupDay | null | undefined> {
  const row = await viewerLeagueRow(ctx.db, ctx.viewer.id, leagueId)
  if (!row) return undefined
  return fromProvider(
    ctx,
    row,
    'day',
    'Couldn’t read that day from ESPN.',
    () =>
      readDay(
        ctx.env,
        ctx.viewer.id,
        row.id,
        input.scoringPeriod,
        input.teamId,
      ),
    { scoringPeriod: input.scoringPeriod },
  )
}

/**
 * Another Matchup in one of the Viewer's leagues, in full: read from its
 * provider now, never stored. Null when it isn't one of that league's
 * Matchups any more.
 */
export async function readOtherMatchup(
  ctx: ViewerContext,
  leagueId: string,
  input: z.output<typeof leagueMatchupInput>,
): Promise<MatchupView | null | undefined> {
  const row = await viewerLeagueRow(ctx.db, ctx.viewer.id, leagueId)
  if (!row) return undefined
  return fromProvider(
    ctx,
    row,
    'league-matchup',
    `Couldn’t read that matchup from ${providerName(row)}.`,
    () =>
      row.provider === 'sleeper'
        ? readSleeperLeagueMatchup(ctx.db, row, input.teamId)
        : readLeagueMatchup(ctx.env, ctx.viewer.id, row, input.teamId),
  )
}

/** A league's Activity, read from its provider while the Viewer looks. */
export async function readLeagueActivity(
  ctx: ViewerContext,
  leagueId: string,
): Promise<LeagueActivity | null | undefined> {
  const row = await viewerLeagueRow(ctx.db, ctx.viewer.id, leagueId)
  if (!row) return undefined
  return fromProvider(
    ctx,
    row,
    'league-activity',
    `Couldn’t read the league’s activity from ${providerName(row)}.`,
    () =>
      row.provider === 'sleeper'
        ? readSleeperActivity(ctx.db, row)
        : readActivity(ctx.env, ctx.viewer.id, row),
  )
}

/**
 * A football points league's What-if standings (null for any other
 * league): finished weeks not yet kept are read from the provider now.
 */
export async function readLeagueWhatIf(
  ctx: ViewerContext,
  leagueId: string,
): Promise<LeagueWhatIf | null | undefined> {
  const row = await viewerLeagueRow(ctx.db, ctx.viewer.id, leagueId)
  if (!row) return undefined
  return fromProvider(
    ctx,
    row,
    'what-if',
    `Couldn’t read past weeks from ${providerName(row)}.`,
    () => readWhatIf(ctx.env, ctx.viewer.id, row),
  )
}

/**
 * A league's History: every season its provider keeps, those complete
 * read once and kept, the one being played at most hourly.
 */
export async function readLeagueHistory(
  ctx: ViewerContext,
  leagueId: string,
): Promise<LeagueHistory | null | undefined> {
  const row = await viewerLeagueRow(ctx.db, ctx.viewer.id, leagueId)
  if (!row) return undefined
  return fromProvider(
    ctx,
    row,
    'league-history',
    `Couldn’t read the league’s history from ${providerName(row)}.`,
    () => readHistory(ctx.env, ctx.viewer.id, row),
  )
}

/**
 * A Who Has? encounter to offer now, if any: one of the Viewer's open
 * ones (fresh, unanswered, in a league they show and opted into Who
 * Has?), picked at random; and their record.
 */
export async function readWhoHas(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  now: number = Date.now(),
  random: () => number = Math.random,
): Promise<z.output<typeof whoHasSchema>> {
  const since = new Date(now - WHO_HAS_FOR_MS).toISOString()
  const [open, record] = await Promise.all([
    db
      .select({
        id: whoHas.id,
        sport: fantasyLeagues.sport,
        leagueName: fantasyLeagues.name,
        player: whoHas.player,
        status: whoHas.status,
        options: whoHas.options,
      })
      .from(whoHas)
      .innerJoin(fantasyLeagues, eq(fantasyLeagues.id, whoHas.leagueRowId))
      .where(
        and(
          eq(whoHas.viewerId, viewer.id),
          isNull(whoHas.answeredAt),
          gte(whoHas.createdAt, since),
          eq(fantasyLeagues.enabled, true),
          eq(fantasyLeagues.whoHasEnabled, true),
        ),
      )
      .limit(20),
    whoHasRecord(db, viewer.id),
  ])
  const encounter =
    open.length === 0 ? null : open[Math.floor(random() * open.length)]
  return { encounter, record }
}

async function whoHasRecord(
  db: Database,
  viewerId: string,
): Promise<WhoHasRecord> {
  const row = await db
    .select({
      answered: sql<number>`count(${whoHas.guessTeamId})`,
      right: sql<number>`coalesce(sum(${whoHas.guessTeamId} = ${whoHas.ownerTeamId}), 0)`,
    })
    .from(whoHas)
    .where(eq(whoHas.viewerId, viewerId))
    .get()
  return {
    right: Number(row?.right ?? 0),
    answered: Number(row?.answered ?? 0),
  }
}

/**
 * Answer a Who Has? encounter (or pass on it, with no team): it's never
 * offered again. Says who has the Player, and the Viewer's record. Null
 * when it isn't one of theirs. Answering twice keeps the first answer.
 */
export async function answerWhoHas(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  id: string,
  input: z.output<typeof whoHasAnswerInput>,
): Promise<z.output<typeof whoHasAnswerSchema> | null> {
  const row = await db
    .select()
    .from(whoHas)
    .where(and(eq(whoHas.id, id), eq(whoHas.viewerId, viewer.id)))
    .get()
  if (!row) return null
  if (row.answeredAt === null)
    await db
      .update(whoHas)
      .set({ answeredAt: new Date().toISOString(), guessTeamId: input.teamId })
      .where(and(eq(whoHas.id, row.id), isNull(whoHas.answeredAt)))
  return {
    ownerTeamId: row.ownerTeamId,
    record: await whoHasRecord(db, viewer.id),
  }
}
