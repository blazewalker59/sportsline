/**
 * The Outlook as a plain function of (Viewer, validated input), shared by
 * the web's server function (./server) and `/api/v1/outlook`
 * (docs/adr/0013). Only what's stored, and only this Viewer's: nothing here
 * calls Kalshi, ESPN or Sleeper. Server-only.
 */

import { inArray } from 'drizzle-orm'
import { z } from 'zod'
import { buildOutlook } from './outlook'
import type { Outlook } from './outlook'
import type { ViewerContext } from '@/lib/viewer/context'
import type { Follow, GameSummary } from '@/lib/model/timeline'
import type { GameBox } from '@/lib/model/types'
import { gameIsLive, games, players } from '@/lib/db/schema'
import { inChunks } from '@/lib/kalshi/inChunks'
import { readPredictions } from '@/lib/kalshi/read'
import { parseTimelineScope } from '@/lib/model/scope'
import { sportsDayOf } from '@/lib/model/sportsDay'
import { followsGame } from '@/lib/model/timeline'
import { readDayGames } from '@/lib/timeline/read'
import { resolveScope } from '@/lib/timeline/scopes'
import { isLiveGame } from '@/lib/timeline/stakes'
import { viewerReads } from '@/lib/timeline/viewerReads'

/** The Scopes the Games tab stands for. */
const isGamesScope = (scope: string) =>
  scope === 'all' || scope === 'following' || scope.startsWith('league:')

export const outlookInput = z
  .object({
    /** Which Games: `all` (the default), `following` or `league:<league>`. */
    scope: z
      .string()
      .max(220)
      .refine(
        (s) => isGamesScope(s) && parseTimelineScope(s) !== undefined,
        'Unknown scope',
      )
      .default('all'),
  })
  .meta({ id: 'OutlookInput' })

export async function readOutlook(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  data: z.output<typeof outlookInput>,
  now: Date = new Date(),
): Promise<Outlook> {
  const reader = { db, viewer }
  const reads = viewerReads(reader)
  const [{ follows }, kalshi, espn, sleeper] = await Promise.all([
    resolveScope(reader, parseTimelineScope(data.scope)!, reads),
    reads.kalshi(),
    reads.espn(),
    reads.sleeper(),
  ])
  // A followed Player's Game is their Team's: the Game alone can't say.
  const followed = follows.flatMap((f) =>
    f.kind === 'player' ? [f.playerId] : [],
  )
  const [today, changed, predictions, leagues, theirTeams] = await Promise.all([
    readDayGames({ db }, { sportsDay: sportsDayOf(now) }),
    db
      .select({ id: games.id, at: games.updatedAt })
      .from(games)
      .where(gameIsLive),
    // Each only while it's linked, as Stakes read them (stakesRead.ts).
    kalshi ? readPredictions(reader, { openOnly: true }) : [],
    espn || sleeper ? reads.fantasyLeagues() : [],
    inChunks(followed, (part) =>
      db
        .select({ teamId: players.teamId })
        .from(players)
        .where(inArray(players.id, part)),
    ),
  ])
  const covered: ReadonlyArray<Follow> = [
    ...follows,
    ...theirTeams.flatMap(({ teamId }) =>
      teamId ? [{ kind: 'team' as const, teamId }] : [],
    ),
  ]

  // Every Game a Leg is on: one that ran past the Sports Day's end is live
  // still, and a finished one can have lost its Combo.
  const all = new Map<string, GameSummary>(today.map((g) => [g.id, g]))
  const counted = new Set<string>()
  for (const { game, playerId, teamId } of predictions.flatMap((p) => p.legs)) {
    if (!game) continue
    if (!all.has(game.id) && isLiveGame(game)) all.set(game.id, game)
    if ((playerId || teamId) && (isLiveGame(game) || game.status === 'final'))
      counted.add(game.id)
  }
  const people = new Set([
    ...predictions.flatMap((p) => p.legs.flatMap((l) => l.playerId ?? [])),
    ...leagues.flatMap((l) =>
      (l.matchup?.mine.lineup ?? []).flatMap((p) => p.playerId ?? []),
    ),
  ])
  const [boxes, faces] = await Promise.all([
    inChunks([...counted], (part) =>
      db
        .select({ id: games.id, box: games.box })
        .from(games)
        .where(inArray(games.id, part)),
    ),
    inChunks([...people], (part) =>
      db
        .select({ id: players.id, url: players.headshotUrl })
        .from(players)
        .where(inArray(players.id, part)),
    ),
  ])
  return buildOutlook({
    now,
    games: [...all.values()].filter((g) => followsGame(g, covered)),
    changedAt: new Map(changed.map((g) => [g.id, g.at])),
    boxes: new Map(
      boxes.flatMap((b): Array<[string, GameBox]> =>
        b.box ? [[b.id, b.box]] : [],
      ),
    ),
    headshots: new Map(
      faces.flatMap((f): Array<[string, string]> =>
        f.url ? [[f.id, f.url]] : [],
      ),
    ),
    predictions,
    leagues,
  })
}
