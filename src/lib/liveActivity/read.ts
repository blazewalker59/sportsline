/**
 * The Live Activity settings as plain functions of (Viewer, input), so the
 * web's server functions (./server) and `/api/v1/live-activity` run the
 * same code (docs/adr/0013). Owner-only (docs/adr/0014): anyone else gets
 * a 403. Server-only.
 */

import { liveActivityInput } from './schema'
import {
  harkWebhookFor,
  mayUseLiveActivity,
  readSettings,
  writeSettings,
} from './settings'
import type { z } from 'zod'
import type { LiveActivityTest, LiveActivityView } from './schema'
import type { ViewerContext } from '@/lib/viewer/context'
import { UserError } from '@/lib/userError'
import { sportsDayOf } from '@/lib/model/sportsDay'
import { readDayGames, readGameSummaries } from '@/lib/timeline/read'
import { readFantasyLeagues } from '@/lib/fantasy/read'

export { liveActivityInput }

const FORBIDDEN = 'Live Activities are only for the owner of this Sportsline'

function owner(ctx: ViewerContext): void {
  if (!mayUseLiveActivity(ctx.env, ctx.viewer)) {
    console.warn('[live-activity] denied', { viewerId: ctx.viewer.id })
    throw new UserError(FORBIDDEN, 403)
  }
}

function stub(ctx: ViewerContext) {
  return ctx.env.LIVE_ACTIVITY.get(
    ctx.env.LIVE_ACTIVITY.idFromName(ctx.viewer.id),
  )
}

const RANK: Record<string, number> = {
  live: 0,
  delayed: 0,
  scheduled: 1,
  final: 2,
  postponed: 3,
}

export async function readLiveActivity(
  ctx: ViewerContext,
): Promise<LiveActivityView> {
  owner(ctx)
  const settings = await readSettings(ctx.db, ctx.viewer.id)
  const [day, leagues, status] = await Promise.all([
    readDayGames(ctx, { sportsDay: sportsDayOf(new Date()) }),
    readFantasyLeagues(ctx),
    stub(ctx).status(),
  ])
  const pinned =
    settings.pinnedGameId && !day.some((g) => g.id === settings.pinnedGameId)
      ? await readGameSummaries(ctx.db, [settings.pinnedGameId])
      : []
  const games = [...day, ...pinned]
    .map((g, i) => ({ g, i }))
    .sort(
      (a, b) => (RANK[a.g.status] ?? 4) - (RANK[b.g.status] ?? 4) || a.i - b.i,
    )
    .map(({ g }) => ({
      id: g.id,
      label: `${g.awayTeam.abbreviation} @ ${g.homeTeam.abbreviation} · ${g.league.toUpperCase()}`,
      status: g.status,
    }))
  return {
    settings,
    configured: harkWebhookFor(ctx.env, ctx.viewer) !== null,
    status,
    games,
    matchups: leagues
      .filter((l) => l.enabled && l.matchup)
      .map((l) => ({ id: l.id, label: l.name })),
  }
}

export async function saveLiveActivity(
  ctx: ViewerContext,
  input: z.output<typeof liveActivityInput>,
): Promise<LiveActivityView> {
  owner(ctx)
  const pinnedGameId =
    input.mode === 'game' ? (input.pinnedGameId ?? null) : null
  const pinnedLeagueRowId =
    input.mode === 'fantasy' ? (input.pinnedLeagueRowId ?? null) : null
  if (
    pinnedGameId &&
    (await readGameSummaries(ctx.db, [pinnedGameId])).length === 0
  )
    throw new UserError('No such Game', 404)
  if (
    pinnedLeagueRowId &&
    !(await readFantasyLeagues(ctx)).some((l) => l.id === pinnedLeagueRowId)
  )
    throw new UserError('No such Fantasy league', 404)
  await writeSettings(ctx.db, ctx.viewer.id, {
    mode: input.mode,
    pinnedGameId,
    pinnedLeagueRowId,
    style: input.style,
  })
  await stub(ctx).configure(ctx.viewer.id)
  console.log('[live-activity] settings', {
    viewerId: ctx.viewer.id,
    mode: input.mode,
    style: input.style,
  })
  return readLiveActivity(ctx)
}

export async function testLiveActivity(
  ctx: ViewerContext,
): Promise<LiveActivityTest> {
  owner(ctx)
  if (!harkWebhookFor(ctx.env, ctx.viewer))
    return {
      sent: false,
      retryInSeconds: null,
      message: 'No Hark webhook is set up (HARK_WEBHOOK_URL)',
    }
  const s = stub(ctx)
  await s.ensure(ctx.viewer.id)
  return s.sendTest()
}
