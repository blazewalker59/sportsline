/**
 * Scopes on the server (docs/adr/0013, "Scopes on the server"): what a
 * Timeline Scope covers for a Viewer, from what D1 knows of them (their
 * Follows, League row, open Predictions and Fantasy Matchups), and the tabs
 * they see. The rule itself is the web's own (coverScope, src/lib/model/
 * scope.ts); this reads its inputs. The web's Timeline and `/api/v1`
 * both read Scopes through here, so neither builds Follows itself.
 * Server-only.
 */

import { and, desc, eq } from 'drizzle-orm'
import { viewerReads } from './viewerReads'
import { inJson } from './coverage'
import type { z } from 'zod'
import type { scopesSchema } from '@/lib/api/schemas'
import type { ViewerContext } from '@/lib/viewer/context'
import type { ScopeBasis, ScopeSetup, TimelineScope } from '@/lib/model/scope'
import type { Follow } from '@/lib/model/timeline'
import type { League } from '@/lib/model/types'
import type { FantasyLeagueView } from '@/lib/fantasy/read'
import type { ViewerReads } from './viewerReads'
import { games, predictionLegs, predictions } from '@/lib/db/schema'
import {
  coverScope,
  defaultScope,
  matchupLeagues,
  narrowedTo,
  scopeSetup,
} from '@/lib/model/scope'
import { LEAGUE_LABELS, visibleRowItems } from '@/lib/model/leagues'
import { isCollege } from '@/lib/model/types'
import { followEntries, readLeagueSettings } from '@/lib/viewer/read'
import { readKalshiConnection } from '@/lib/kalshi/read'
import { readFantasyLeagues } from '@/lib/fantasy/read'
import { sealer } from '@/lib/sealed/keys'

type Reader = Pick<ViewerContext, 'db' | 'viewer'>

/**
 * The Games each open Prediction's Legs depend on, in the Predictions
 * screen's order: what readPredictions gives the web, without the prices.
 */
export async function readOpenPredictionGames({
  db,
  viewer,
}: Reader): Promise<ScopeBasis['openPredictions']> {
  const s = await sealer(db, viewer.id)
  const legs = (
    await db
      .select({
        openedAt: predictions.openedAt,
        leg: {
          predictionId: predictionLegs.predictionId,
          position: predictionLegs.position,
          gameId: predictionLegs.gameId,
        },
      })
      .from(predictions)
      .innerJoin(
        predictionLegs,
        eq(predictionLegs.predictionId, predictions.id),
      )
      .where(
        and(
          eq(predictions.viewerId, viewer.id),
          eq(predictions.status, 'open'),
        ),
      )
      .orderBy(desc(predictions.openedAt), predictionLegs.position)
  ).map((row) => ({ ...row, leg: s.open(predictionLegs, row.leg) }))
  const gameIds = [...new Set(legs.flatMap(({ leg }) => leg.gameId ?? []))]
  const leagueOf = new Map(
    gameIds.length === 0
      ? []
      : (
          await db
            .select({ id: games.id, league: games.league })
            .from(games)
            .where(inJson(games.id, gameIds))
        ).map((g) => [g.id, g.league]),
  )
  const rows = legs
    .flatMap(({ openedAt, leg }) => {
      const league = leagueOf.get(leg.gameId ?? '')
      return league
        ? [
            {
              openedAt,
              predictionId: leg.predictionId,
              gameId: leg.gameId!,
              league,
            },
          ]
        : []
    })
    // Made at the same moment: by id, as the Predictions screen has them.
    .sort((a, b) =>
      a.openedAt === b.openedAt
        ? a.predictionId < b.predictionId
          ? -1
          : a.predictionId > b.predictionId
            ? 1
            : 0
        : 0,
    )
  const byPrediction = new Map<
    string,
    Array<{ game: { id: string; league: League } }>
  >()
  for (const r of rows) {
    const its = byPrediction.get(r.predictionId) ?? []
    its.push({ game: { id: r.gameId, league: r.league } })
    byPrediction.set(r.predictionId, its)
  }
  return [...byPrediction.values()].map((its) => ({ legs: its }))
}

/**
 * One of the Viewer's Predictions (any status) as narrowing to it reads
 * it: its Legs' Players and Games, in order. Null if they have none by
 * that id.
 */
export async function readPredictionLegs(
  { db, viewer }: Reader,
  id: string,
): Promise<NonNullable<ScopeBasis['prediction']> | null> {
  const s = await sealer(db, viewer.id)
  const found = await db
    .select({ predictionId: predictions.id, leg: predictionLegs })
    .from(predictions)
    .leftJoin(predictionLegs, eq(predictionLegs.predictionId, predictions.id))
    .where(and(eq(predictions.viewerId, viewer.id), s.is(predictions.id, id)))
    .orderBy(predictionLegs.position)
  if (found.length === 0) return null
  const rows = found.map(({ leg }) => {
    const own = leg && s.open(predictionLegs, leg)
    return { playerId: own?.playerId ?? null, gameId: own?.gameId ?? null }
  })
  // No Legs at all reads as one row of nulls, which covers nothing either.
  return {
    legs: rows.map((r) => ({
      playerId: r.playerId,
      game: r.gameId ? { id: r.gameId } : null,
    })),
  }
}

/** Is any Fantasy provider linked (ESPN or Sleeper)? */
async function fantasyLinked(reads: ViewerReads): Promise<boolean> {
  const [espn, sleeper] = await Promise.all([reads.espn(), reads.sleeper()])
  return espn !== null || sleeper !== null
}

const none = <T>(): Promise<ReadonlyArray<T>> => Promise.resolve([])

/**
 * What coverScope needs for this Scope, read from D1, and only that: a
 * League's Scope reads nothing, a college one its opt-ins, Fantasy its
 * Matchups. Whatever a Scope doesn't read is left empty. `reads` shares
 * the Viewer's connection and league reads with the rest of one read
 * (./viewerReads); by default this reads its own.
 */
export async function readScopeBasis(
  reader: Reader,
  scope: TimelineScope,
  reads: ViewerReads = viewerReads(reader),
): Promise<ScopeBasis> {
  const { db, viewer } = reader
  const college = isCollege(scope as League)
  const narrowed = narrowedTo(scope)
  const needs = {
    followed: scope === 'all' || scope === 'following' || college,
    leagues: scope === 'all' || scope === 'following',
    predictions: scope === 'all' || scope === 'predictions' || college,
    kalshi: scope === 'predictions' || narrowed?.kind === 'prediction',
    fantasy: scope === 'fantasy' || narrowed?.kind === 'matchup',
  }
  const [
    followed,
    leagues,
    openPredictions,
    kalshi,
    fantasyLeagues,
    linked,
    prediction,
  ] = await Promise.all([
    needs.followed ? followEntries(db, viewer.id) : none<never>(),
    needs.leagues ? readLeagueSettings(db, viewer.id) : null,
    needs.predictions ? readOpenPredictionGames(reader) : none<never>(),
    needs.kalshi ? reads.kalshi() : null,
    needs.fantasy ? reads.fantasyLeagues() : none<never>(),
    needs.fantasy ? fantasyLinked(reads) : false,
    narrowed?.kind === 'prediction'
      ? readPredictionLegs(reader, narrowed.id)
      : null,
  ])
  return {
    followed,
    leagues: leagues ?? { order: [], hidden: [] },
    openPredictions,
    fantasyLeagues,
    kalshiLinked: kalshi !== null,
    fantasyLinked: linked,
    ...(narrowed?.kind === 'prediction' && { prediction }),
    // The Fantasy Scope's own rule: a league that's on, with a Matchup.
    ...(narrowed?.kind === 'matchup' && {
      matchup:
        matchupLeagues<FantasyLeagueView>(fantasyLeagues).find(
          (l) => l.id === narrowed.id,
        ) ?? null,
    }),
  }
}

/**
 * What a Scope's Timeline covers for this Viewer: its Follows, or what the
 * Scope still needs first (`setup`, with no Follows).
 */
export async function resolveScope(
  reader: Reader,
  scope: TimelineScope,
  reads?: ViewerReads,
): Promise<{ follows: ReadonlyArray<Follow>; setup: ScopeSetup | null }> {
  return coverScope(scope, await readScopeBasis(reader, scope, reads))
}

/**
 * The Scopes the native apps are offered as tabs. The Mac app and older
 * iPhone builds show all four; the web's own navigation is SCOPE_TABS.
 */
const NATIVE_TABS = [
  ['following', 'Following'],
  ['all', 'All'],
  ['predictions', 'Predictions'],
  ['fantasy', 'Fantasy'],
] as const

export type ScopeTabs = z.output<typeof scopesSchema>

/** The Viewer's tabs and League row, as the web's navigation shows them. */
export async function readScopeTabs(reader: Reader): Promise<ScopeTabs> {
  const { db, viewer } = reader
  const [followed, settings, kalshi, fantasyLeagues, linked] =
    await Promise.all([
      followEntries(db, viewer.id),
      readLeagueSettings(db, viewer.id),
      readKalshiConnection(reader),
      readFantasyLeagues(reader),
      fantasyLinked(viewerReads(reader)),
    ])
  const basis = {
    followed,
    fantasyLeagues,
    kalshiLinked: kalshi !== null,
    fantasyLinked: linked,
  }
  return {
    default: defaultScope(followed.map((f) => f.follow)) as 'following' | 'all',
    tabs: NATIVE_TABS.map(([tab, label]) => ({
      tab,
      scope: tab,
      label,
      setup: scopeSetup(tab, basis),
    })),
    leagues: visibleRowItems(settings).map((league) => ({
      scope: `league:${league}`,
      league,
      label: LEAGUE_LABELS[league],
    })),
  }
}
