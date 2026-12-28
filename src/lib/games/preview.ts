/**
 * A Game's preview (CONTEXT.md, "Game Preview") for its Game Detail, with
 * its leaders matched to our Players. Server-only.
 */

import { and, eq, inArray } from 'drizzle-orm'
import type { z } from 'zod'
import type { gamePreviewSchema } from '@/lib/api/schemas'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { GameSummary } from '@/lib/model/timeline'
import type { PreviewLeader, SourcePreview } from '@/lib/sources'
import { sourceIds } from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'
import { fetchPreview, sourceFor } from '@/lib/sources'

export type GamePreview = z.output<typeof gamePreviewSchema>

/** A preview read this recently is shown again; a failed one, sooner. */
const FRESH_MS = 5 * 60_000
const FAILED_MS = 30_000

/**
 * Per isolate, as teams/games.ts keeps its syncs: that bounds the calls to
 * ESPN without a table. Only what came back is kept, never the promise: a
 * Worker can't await another request's I/O.
 */
const recent = new Map<
  string,
  { until: number; preview: SourcePreview | null }
>()

export function clearPreviews() {
  recent.clear()
}

async function readSource(
  db: Database,
  game: GameSummary,
): Promise<SourcePreview | null> {
  const id = await db
    .select({ sourceId: sourceIds.sourceId })
    .from(sourceIds)
    .where(
      and(
        eq(sourceIds.entity, 'game'),
        eq(sourceIds.source, sourceFor(game.league).source),
        eq(sourceIds.internalId, game.id),
      ),
    )
    .get()
  if (!id) return null
  return fetchPreview({
    league: game.league,
    sourceGameId: id.sourceId,
    sportsDay: game.sportsDay,
    startsAt: game.startsAt,
    awayName: game.awayTeam.name,
    homeName: game.homeTeam.name,
  })
}

/** What's known before the Game starts; null if ESPN has nothing, or fails. */
export async function readGamePreview(
  { db, env }: { db: Database; env: CloudflareEnv },
  game: GameSummary,
  now = Date.now(),
): Promise<GamePreview | null> {
  const { source } = sourceFor(game.league)
  for (const [k, v] of recent) if (v.until <= now) recent.delete(k)
  let kept = recent.get(game.id)
  if (!kept) {
    try {
      kept = { until: now + FRESH_MS, preview: await readSource(db, game) }
    } catch (error) {
      await reportError(env, 'source', error, {
        step: 'preview',
        league: game.league,
      })
      kept = { until: now + FAILED_MS, preview: null }
    }
    recent.set(game.id, kept)
  }
  const { preview } = kept
  if (!preview) return null

  const ids = preview.leaders.flatMap((l) =>
    [l.away?.sourceId, l.home?.sourceId].filter((id) => id != null),
  )
  const known = new Map(
    ids.length === 0
      ? []
      : (
          await db
            .select({ sourceId: sourceIds.sourceId, id: sourceIds.internalId })
            .from(sourceIds)
            .where(
              and(
                eq(sourceIds.entity, 'player'),
                eq(sourceIds.source, source),
                inArray(sourceIds.sourceId, ids),
              ),
            )
        ).map((r) => [r.sourceId, r.id]),
  )
  const leader = (l: PreviewLeader | null) =>
    l && {
      playerId: (l.sourceId && known.get(l.sourceId)) || null,
      name: l.name,
      headshotUrl: l.headshotUrl,
      value: l.value,
    }
  return {
    ...preview,
    leaders: preview.leaders.map((l) => ({
      label: l.label,
      away: leader(l.away),
      home: leader(l.home),
    })),
  }
}
