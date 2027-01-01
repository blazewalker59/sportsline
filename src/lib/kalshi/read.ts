/**
 * The Viewer's Kalshi reads as plain functions of (Viewer, db): their
 * connection, their Predictions (each with its Odds, Legs and Progress for
 * the Predictions screen) and compactly for their Record (CONTEXT.md).
 * Shared by the server functions (./server, ./predictionViews) and
 * `/api/v1/predictions` (src/lib/api/v1.ts), so web and native read the
 * same thing (docs/adr/0013). Only what's stored: nothing here calls
 * Kalshi. Server-only.
 */

import {
  aliasedTable,
  and,
  desc,
  eq,
  getTableColumns,
  gte,
  inArray,
} from 'drizzle-orm'
import { legStatus } from './legState'
import { progressOf } from './props'
import {
  bookChance,
  maxPayout,
  positionValue,
  predictionYesChance,
} from './pricing'
import { inChunks } from './inChunks'
import type {
  kalshiConnectionSchema,
  legViewSchema,
  predictionViewSchema,
} from '@/lib/api/schemas'
import type { z } from 'zod'
import type { RecordEntry } from './record'
import type { ViewerContext } from '@/lib/viewer/context'
import {
  games,
  kalshiAccounts,
  kalshiMarkets,
  kalshiPrices,
  players,
  predictionLegs,
  predictions,
  teams,
} from '@/lib/db/schema'
import { toGameSummary } from '@/lib/live/rows'
import { sealer } from '@/lib/sealed/keys'

export type LegView = z.output<typeof legViewSchema>

export type PredictionView = z.output<typeof predictionViewSchema>

const HISTORY_MS = 24 * 3_600_000
const SETTLED_SHOWN = 100

/**
 * The Viewer's Predictions, open first then the latest settled. `openOnly`
 * (the Timeline's Stakes): just the open ones, without their chance's
 * history. `id`: only that one, however old. `overSince`: just those settled
 * or sold since then.
 */
export async function readPredictions(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  {
    openOnly = false,
    id,
    overSince,
  }: { openOnly?: boolean; id?: string; overSince?: string } = {},
): Promise<Array<PredictionView>> {
  const viewerId = viewer.id
  const s = await sealer(db, viewerId)
  const only = id === undefined ? undefined : s.is(predictions.id, id)
  const [open, settled] = await Promise.all([
    overSince !== undefined
      ? []
      : db
          .select()
          .from(predictions)
          .where(
            and(
              eq(predictions.viewerId, viewerId),
              eq(predictions.status, 'open'),
              only,
            ),
          )
          .orderBy(desc(predictions.openedAt)),
    openOnly
      ? []
      : db
          .select()
          .from(predictions)
          .where(
            and(
              eq(predictions.viewerId, viewerId),
              inArray(predictions.status, ['settled', 'closed']),
              only,
              overSince === undefined
                ? undefined
                : gte(predictions.settledAt, overSince),
            ),
          )
          .orderBy(desc(predictions.settledAt), desc(predictions.updatedAt))
          .limit(SETTLED_SHOWN),
  ])
  const all = s.opened(predictions, [...open, ...settled])
  if (all.length === 0) return []
  const ids = all.map((p) => p.id)

  // In parts: D1 binds at most 100 parameters, and history grows.
  const legs = s
    .opened(
      predictionLegs,
      await inChunks(ids, (part) =>
        db
          .select()
          .from(predictionLegs)
          .where(s.any(predictionLegs.predictionId, part))
          .orderBy(predictionLegs.predictionId, predictionLegs.position),
      ),
    )
    .map((leg) => ({ leg }))
  const playerIds = [
    ...new Set(legs.flatMap((l) => (l.leg.playerId ? [l.leg.playerId] : []))),
  ]
  const tickers = [
    ...new Set([
      ...all.map((p) => p.marketTicker),
      ...legs.map((l) => l.leg.marketTicker),
    ]),
  ]
  const gameIds = [
    ...new Set(legs.flatMap((l) => (l.leg.gameId ? [l.leg.gameId] : []))),
  ]
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const [marketRows, playerRows, gameRows, history] = await Promise.all([
    inChunks(tickers, (part) =>
      db.select().from(kalshiMarkets).where(s.any(kalshiMarkets.ticker, part)),
    ),
    inChunks(playerIds, (part) =>
      db
        .select({ id: players.id, name: players.name })
        .from(players)
        .where(inArray(players.id, part)),
    ),
    inChunks(gameIds, (part) =>
      db
        .select({ game: games, away, home })
        .from(games)
        .innerJoin(away, eq(away.id, games.awayTeamId))
        .innerJoin(home, eq(home.id, games.homeTeamId))
        .where(inArray(games.id, part)),
    ),
    inChunks(
      openOnly
        ? []
        : all.flatMap((p) => (p.status === 'open' ? [p.marketTicker] : [])),
      (part) =>
        db
          .select()
          .from(kalshiPrices)
          .where(
            and(
              s.any(kalshiPrices.ticker, part),
              gte(
                kalshiPrices.at,
                new Date(Date.now() - HISTORY_MS).toISOString().slice(0, 16),
              ),
            ),
          )
          .orderBy(kalshiPrices.at),
    ),
  ])
  const marketBy = new Map(
    s.opened(kalshiMarkets, marketRows).map((m) => [m.ticker, m]),
  )
  const playerNames = new Map(playerRows.map((p) => [p.id, p.name]))
  const gameBy = new Map(
    gameRows.map((r) => [r.game.id, toGameSummary(r.game, r.away, r.home)]),
  )
  const boxBy = new Map(gameRows.map((r) => [r.game.id, r.game.box]))
  const yesChance = (ticker: string): number | null => {
    const m = marketBy.get(ticker)
    return m ? bookChance(m) : null
  }
  const forSide = (chance: number | null, side: 'yes' | 'no') =>
    chance === null ? null : side === 'yes' ? chance : 1 - chance
  // Each Prediction's Legs and each market's history, in their order.
  const legsOf = groupBy(legs, (l) => l.leg.predictionId)
  const historyOf = groupBy(s.opened(kalshiPrices, history), (h) => h.ticker)

  return all.map((p): PredictionView => {
    const m = marketBy.get(p.marketTicker)
    const own = legsOf.get(p.id) ?? []
    // A Combo has no book: its chance (and cash-out) come from its Legs.
    const yes = predictionYesChance(
      p.kind,
      m,
      own.map(({ leg }) => ({
        side: leg.side,
        yesChance: yesChance(leg.marketTicker),
        result: marketBy.get(leg.marketTicker)?.result,
      })),
    )
    const pricedAt =
      p.status === 'open' && yes !== null
        ? pricedAtOf(
            p.kind === 'combo'
              ? own.map(({ leg }) => marketBy.get(leg.marketTicker))
              : [m],
          )
        : undefined
    return {
      id: p.id,
      kind: p.kind,
      side: p.side,
      title: p.title,
      contracts: p.contracts,
      cost: p.cost,
      status: p.status,
      result: p.result,
      payout: p.payout,
      pnl: p.pnl,
      ...(p.sold && { sold: p.sold }),
      openedAt: p.openedAt,
      settledAt: p.settledAt,
      chance: p.status === 'open' ? forSide(yes, p.side) : null,
      ...(pricedAt && { pricedAt }),
      entryChance: p.contracts > 0 ? p.cost / p.contracts : null,
      value:
        p.status === 'open'
          ? positionValue(p.kind, p.side, p.contracts, m, yes)
          : null,
      ...(p.status === 'open' && {
        maxPayout: maxPayout(
          p.side,
          p.contracts,
          m,
          // A single's one Leg is its own market, whichever side is held.
          p.kind === 'combo'
            ? own.map(({ leg }) => ({
                side: leg.side,
                yesChance: null,
                result: marketBy.get(leg.marketTicker)?.result,
                settlementValue: marketBy.get(leg.marketTicker)
                  ?.settlementValue,
              }))
            : [],
        ),
      }),
      history: (historyOf.get(p.marketTicker) ?? []).map((h) => ({
        at: h.at,
        chance: p.side === 'yes' ? h.chance : 1 - h.chance,
      })),
      legs: own.map(({ leg }) => {
        const lm = marketBy.get(leg.marketTicker)
        const game = leg.gameId ? (gameBy.get(leg.gameId) ?? null) : null
        return {
          title: leg.title,
          side: leg.side,
          eventTicker: leg.eventTicker,
          chance: forSide(yesChance(leg.marketTicker), leg.side),
          ...legStatus(leg.side, lm?.result),
          game,
          playerId: leg.playerId,
          playerName: playerNames.get(leg.playerId ?? '') ?? null,
          teamId: leg.teamId,
          progress: game
            ? progressOf({
                league: game.league,
                eventTicker: leg.eventTicker,
                title: leg.title,
                floorStrike: lm?.floorStrike ?? null,
                game,
                box: boxBy.get(game.id) ?? null,
                teamId: leg.teamId,
                playerId: leg.playerId,
              })
            : null,
        }
      }),
    }
  })
}

/** When the oldest of these markets was read; a decided one doesn't age. */
function pricedAtOf(
  markets: ReadonlyArray<typeof kalshiMarkets.$inferSelect | undefined>,
): string | undefined {
  return markets
    .flatMap((m) => (m && !m.result ? [m.updatedAt] : []))
    .sort()
    .at(0)
}

/** Rows by key, each group in the rows' order. */
function groupBy<T>(rows: ReadonlyArray<T>, key: (row: T) => string) {
  const out = new Map<string, Array<T>>()
  for (const row of rows) {
    const k = key(row)
    const group = out.get(k)
    if (group) group.push(row)
    else out.set(k, [row])
  }
  return out
}

/**
 * Every Prediction the Viewer has made, compactly, for their Record
 * (record.ts builds it on the device, for any range).
 */
export async function readPredictionRecord({
  db,
  viewer,
}: Pick<ViewerContext, 'db' | 'viewer'>): Promise<Array<RecordEntry>> {
  const viewerId = viewer.id
  // Two trips to D1 however many there are: the Legs by the Viewer, not by
  // each Prediction's id, then how their markets came out.
  const s = await sealer(db, viewerId)
  const [rows, legs] = await Promise.all([
    db.select().from(predictions).where(eq(predictions.viewerId, viewerId)),
    db
      .select(getTableColumns(predictionLegs))
      .from(predictions)
      .innerJoin(
        predictionLegs,
        eq(predictionLegs.predictionId, predictions.id),
      )
      .where(eq(predictions.viewerId, viewerId))
      .orderBy(predictionLegs.predictionId, predictionLegs.position),
  ])
  const theirs = s.opened(predictionLegs, legs)
  const results = new Map(
    (theirs.length === 0
      ? []
      : await db
          .select({
            ticker: kalshiMarkets.ticker,
            result: kalshiMarkets.result,
          })
          .from(kalshiMarkets)
          .where(
            s.any(kalshiMarkets.ticker, [
              ...new Set(theirs.map((l) => l.marketTicker)),
            ]),
          )
    ).map((row) => {
      const m = s.open(kalshiMarkets, row)
      return [m.ticker, m.result]
    }),
  )
  const legsOf = new Map<string, Array<RecordEntry['legs'][number]>>()
  for (const l of theirs) {
    const list = legsOf.get(l.predictionId) ?? []
    list.push({
      series: l.eventTicker.split('-')[0],
      playerProp: l.playerId !== null,
      status: legStatus(l.side, results.get(l.marketTicker)).status,
    })
    legsOf.set(l.predictionId, list)
  }
  // By market: the order the table's index gave while its tickers were plain,
  // so entries made at the same moment stay as they were.
  const made = s
    .opened(predictions, rows)
    .sort((a, b) =>
      a.marketTicker < b.marketTicker
        ? -1
        : a.marketTicker > b.marketTicker
          ? 1
          : 0,
    )
  return made.map((r) => ({
    id: r.id,
    kind: r.kind,
    title: r.title,
    cost: r.cost,
    status: r.status,
    result: r.result,
    pnl: r.pnl,
    ...(r.sold && { sold: r.sold }),
    madeAt: r.tradedAt ?? r.openedAt,
    settledAt: r.settledAt,
    entryChance: r.contracts > 0 ? r.cost / r.contracts : null,
    legs: legsOf.get(r.id) ?? [],
  }))
}

export type ChangeDisplay = KalshiConnection['changeDisplay']

export type KalshiConnection = z.output<typeof kalshiConnectionSchema>

/** The Viewer's read-only Kalshi key, or null when they haven't linked one. */
export async function readKalshiConnection({
  db,
  viewer,
}: Pick<ViewerContext, 'db' | 'viewer'>): Promise<KalshiConnection | null> {
  const row = await db
    .select({
      keyId: kalshiAccounts.keyId,
      status: kalshiAccounts.status,
      lastError: kalshiAccounts.lastError,
      syncedAt: kalshiAccounts.syncedAt,
      changeDisplay: kalshiAccounts.changeDisplay,
    })
    .from(kalshiAccounts)
    .where(eq(kalshiAccounts.viewerId, viewer.id))
    .get()
  return row
    ? {
        keyId: row.keyId,
        status: row.status,
        lastError: row.lastError,
        syncedAt: row.syncedAt,
        changeDisplay: row.changeDisplay,
      }
    : null
}
