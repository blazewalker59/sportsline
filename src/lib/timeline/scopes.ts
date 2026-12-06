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
import type { z } from 'zod'
import type { scopesSchema } from '@/lib/api/schemas'
import type { ViewerContext } from '@/lib/viewer/context'
import type { ScopeBasis, ScopeSetup, TimelineScope } from '@/lib/model/scope'
import type { Follow } from '@/lib/model/timeline'
import type { League } from '@/lib/model/types'
import { games, predictionLegs, predictions } from '@/lib/db/schema'
import {
  SCOPE_TABS,
  SCOPE_TAB_LABELS,
  coverScope,
  defaultScope,
  scopeSetup,
} from '@/lib/model/scope'
import { LEAGUE_LABELS, visibleRowItems } from '@/lib/model/leagues'
import { isCollege } from '@/lib/model/types'
import { followEntries, readLeagueSettings } from '@/lib/viewer/read'
import { readKalshiConnection } from '@/lib/kalshi/read'
import {
  readEspnConnection,
  readFantasyLeagues,
  readSleeperConnection,
} from '@/lib/fantasy/read'

type Reader = Pick<ViewerContext, 'db' | 'viewer'>

/**
 * The Games each open Prediction's Legs depend on, in the Predictions
 * screen's order: what readPredictions gives the web, without the prices.
 */
export async function readOpenPredictionGames({
  db,
  viewer,
}: Reader): Promise<ScopeBasis['openPredictions']> {
  const rows = await db
    .select({
      predictionId: predictions.id,
      gameId: games.id,
      league: games.league,
    })
    .from(predictions)
    .innerJoin(predictionLegs, eq(predictionLegs.predictionId, predictions.id))
    .innerJoin(games, eq(games.id, predictionLegs.gameId))
    .where(
      and(eq(predictions.viewerId, viewer.id), eq(predictions.status, 'open')),
    )
    .orderBy(
      desc(predictions.openedAt),
      predictionLegs.predictionId,
      predictionLegs.position,
    )
  const byPrediction = new Map<
    string,
    Array<{ game: { id: string; league: League } }>
  >()
  for (const r of rows) {
    const legs = byPrediction.get(r.predictionId) ?? []
    legs.push({ game: { id: r.gameId, league: r.league } })
    byPrediction.set(r.predictionId, legs)
  }
  return [...byPrediction.values()].map((legs) => ({ legs }))
}

/** Is any Fantasy provider linked (ESPN or Sleeper)? */
async function fantasyLinked(reader: Reader): Promise<boolean> {
  const [espn, sleeper] = await Promise.all([
    readEspnConnection(reader),
    readSleeperConnection(reader),
  ])
  return espn !== null || sleeper !== null
}

const none = <T>(): Promise<ReadonlyArray<T>> => Promise.resolve([])

/**
 * What coverScope needs for this Scope, read from D1, and only that: a
 * League's Scope reads nothing, a college one its opt-ins, Fantasy its
 * Matchups. Whatever a Scope doesn't read is left empty.
 */
export async function readScopeBasis(
  reader: Reader,
  scope: TimelineScope,
): Promise<ScopeBasis> {
  const { db, viewer } = reader
  const college = isCollege(scope as League)
  const needs = {
    followed: scope === 'all' || scope === 'following' || college,
    leagues: scope === 'all' || scope === 'following',
    predictions: scope === 'all' || scope === 'predictions' || college,
    kalshi: scope === 'predictions',
    fantasy: scope === 'fantasy',
  }
  const [followed, leagues, openPredictions, kalshi, fantasyLeagues, linked] =
    await Promise.all([
      needs.followed ? followEntries(db, viewer.id) : none<never>(),
      needs.leagues ? readLeagueSettings(db, viewer.id) : null,
      needs.predictions ? readOpenPredictionGames(reader) : none<never>(),
      needs.kalshi ? readKalshiConnection(reader) : null,
      needs.fantasy ? readFantasyLeagues(reader) : none<never>(),
      needs.fantasy ? fantasyLinked(reader) : false,
    ])
  return {
    followed,
    leagues: leagues ?? { order: [], hidden: [] },
    openPredictions,
    fantasyLeagues,
    kalshiLinked: kalshi !== null,
    fantasyLinked: linked,
  }
}

/**
 * What a Scope's Timeline covers for this Viewer: its Follows, or what the
 * Scope still needs first (`setup`, with no Follows).
 */
export async function resolveScope(
  reader: Reader,
  scope: TimelineScope,
): Promise<{ follows: ReadonlyArray<Follow>; setup: ScopeSetup | null }> {
  return coverScope(scope, await readScopeBasis(reader, scope))
}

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
      fantasyLinked(reader),
    ])
  const basis = {
    followed,
    fantasyLeagues,
    kalshiLinked: kalshi !== null,
    fantasyLinked: linked,
  }
  return {
    default: defaultScope(followed.map((f) => f.follow)) as 'following' | 'all',
    tabs: SCOPE_TABS.map((tab) => ({
      tab,
      scope: tab,
      label: SCOPE_TAB_LABELS[tab],
      setup: scopeSetup(tab, basis),
    })),
    leagues: visibleRowItems(settings).map((league) => ({
      scope: `league:${league}`,
      league,
      label: LEAGUE_LABELS[league],
    })),
  }
}
