/**
 * One Prediction's odds over its life and the Scoring Plays that moved
 * them, as a plain function of (Viewer, id). Shared by the web's
 * Prediction sheet (./predictionDetail) and `GET /api/v1/predictions/{id}`
 * (docs/adr/0013). Only what's stored: nothing here calls Kalshi. Server
 * only.
 */

import {
  aliasedTable,
  and,
  eq,
  gte,
  inArray,
  lte,
  notInArray,
} from 'drizzle-orm'
import { z } from 'zod'
import { inChunks } from './inChunks'
import { cashedOut, postersOf, winnings } from './poster'
import { readPredictions } from './read'
import type { Posters } from './poster'
import type {
  predictionDetailSchema,
  predictionMoveSchema,
} from '@/lib/api/schemasExtras'
import type { ViewerContext } from '@/lib/viewer/context'
import { ODDS_WINDOWS } from '@/lib/api/schemasExtras'
import {
  cashOuts,
  kalshiPrices,
  predictionLegs,
  predictions,
  teams,
  timelineItems,
} from '@/lib/db/schema'
import { toTimelineItem } from '@/lib/live/rows'
import { teamRef } from '@/lib/players/cards'
import { sportsDayOf } from '@/lib/model/sportsDay'
import { formatDay } from '@/lib/time/format'
import { scoringHeadline } from '@/lib/timeline/chat'
import { sealer } from '@/lib/sealed/keys'

export type PredictionMove = z.output<typeof predictionMoveSchema>
export type PredictionDetail = z.output<typeof predictionDetailSchema>
export type OddsWindow = (typeof ODDS_WINDOWS)[number]

export const predictionDetailInput = z.object({
  id: z.string().min(1).max(400),
  /**
   * `life` (the sheet's): since it was made. `day`: its last 24 hours, as
   * a card's line shows.
   */
  window: z.enum(ODDS_WINDOWS).default('life'),
})

/** At most this many plays: enough to explain the swings, not every one. */
const MOVES_SHOWN = 60
const DAY_MS = 24 * 3_600_000

/**
 * The odds on the Viewer's side over the window (kalshi_prices, a point a
 * minute while it's open) and the Scoring Plays in its Games over that
 * time. Null when it isn't one of their Predictions.
 */
export async function readPredictionDetail(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  input: z.output<typeof predictionDetailInput>,
  now: number = Date.now(),
): Promise<PredictionDetail | null> {
  const s = await sealer(db, viewer.id)
  const p = s.maybe(
    predictions,
    await db
      .select()
      .from(predictions)
      .where(
        and(
          s.is(predictions.id, input.id),
          eq(predictions.viewerId, viewer.id),
        ),
      )
      .get(),
  )
  if (!p) return null
  const made = p.tradedAt ?? p.openedAt
  const to = p.settledAt ?? new Date(now).toISOString()
  const from =
    input.window === 'day'
      ? maxIso(made, new Date(Date.parse(to) - DAY_MS).toISOString())
      : made
  const [points, legs] = await Promise.all([
    db
      .select({ at: kalshiPrices.at, chance: kalshiPrices.chance })
      .from(kalshiPrices)
      .where(
        and(
          s.is(kalshiPrices.ticker, p.marketTicker),
          gte(kalshiPrices.at, from.slice(0, 16)),
          lte(kalshiPrices.at, to.slice(0, 16)),
        ),
      )
      .orderBy(kalshiPrices.at),
    db
      .select({
        predictionId: predictionLegs.predictionId,
        gameId: predictionLegs.gameId,
      })
      .from(predictionLegs)
      .where(s.is(predictionLegs.predictionId, p.id))
      .then((rows) => s.opened(predictionLegs, rows)),
  ])
  const history = points
    // A Combo's market has no book: before Combos were priced from
    // their Legs, its points sat at the empty book's midpoint (50%).
    .filter((h) => p.kind !== 'combo' || h.chance !== 0.5)
    .map((h) => ({
      at: h.at,
      chance: p.side === 'yes' ? h.chance : 1 - h.chance,
    }))
  // A settled Prediction ends at its result (a closed market's last
  // quotes are no longer a chance).
  if ((p.result === 'won' || p.result === 'lost') && p.settledAt) {
    const at = p.settledAt.slice(0, 16)
    // One point a minute: the result replaces that minute's quote.
    if (history.at(-1)?.at === at) history.pop()
    history.push({ at, chance: p.result === 'won' ? 1 : 0 })
  }

  const gameIds = [
    ...new Set(legs.flatMap((l) => (l.gameId ? [l.gameId] : []))),
  ]
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const plays = await inChunks(gameIds, (part) =>
    db
      .select({ item: timelineItems, away, home })
      .from(timelineItems)
      .innerJoin(away, eq(away.id, timelineItems.awayTeamId))
      .innerJoin(home, eq(home.id, timelineItems.homeTeamId))
      .where(
        and(
          inArray(timelineItems.gameId, part),
          eq(timelineItems.kind, 'play'),
          eq(timelineItems.significance, 'scoring'),
          eq(timelineItems.status, 'active'),
          gte(timelineItems.occurredAt, from),
          lte(timelineItems.occurredAt, to),
        ),
      ),
  )
  const moves = plays
    .map(({ item, away: a, home: h }): PredictionMove => {
      const play = toTimelineItem(item, teamRef(a), teamRef(h))
      const team =
        play.side === 'away'
          ? play.awayTeam
          : play.side === 'home'
            ? play.homeTeam
            : null
      return {
        at: play.occurredAt,
        headline: scoringHeadline(play),
        description: play.description,
        team: team?.abbreviation ?? null,
        color: team?.colors?.primary ?? null,
      }
    })
    .sort((x, y) => x.at.localeCompare(y.at))
    .slice(-MOVES_SHOWN)
  return {
    history,
    entryChance: p.contracts > 0 ? p.cost / p.contracts : null,
    moves,
    share: await readPosters({ db, viewer }, p),
  }
}

/**
 * Its image to share (./poster): for one that won with nothing sold, or that
 * was cashed out at a profit with none of it left. `sold` is Kalshi's own
 * count, null until it's been read; a cash out from here may be newer than
 * that, and then what it all came to isn't known yet.
 */
async function readPosters(
  { db, viewer }: Pick<ViewerContext, 'db' | 'viewer'>,
  p: typeof predictions.$inferSelect,
): Promise<Posters | null> {
  if (p.sold === null || !(cashedOut(p) ?? winnings(p))) return null
  const s = await sealer(db, viewer.id)
  const [sales, [view]] = await Promise.all([
    db
      .select({
        id: cashOuts.id,
        viewerId: cashOuts.viewerId,
        filledCount: cashOuts.filledCount,
      })
      .from(cashOuts)
      .where(
        and(
          eq(cashOuts.viewerId, viewer.id),
          s.is(cashOuts.marketTicker, p.marketTicker, viewer.id),
          // Anything that may have sold some of it.
          notInArray(cashOuts.status, [
            'quoting',
            'unfilled',
            'failed',
            'expired',
          ]),
        ),
      )
      .then((rows) => s.opened(cashOuts, rows)),
    readPredictions({ db, viewer }, { id: p.id }),
  ])
  if (!view) return null
  const { sold } = p
  if (sold === 0 ? sales.length > 0 : filled(sales) > sold + SAME_COUNT)
    return null
  // The day it was sold, or was over with some sold before. Else the day its
  // last Game belongs to, or when Kalshi settled it.
  const over = sportsDayOf(new Date(p.settledAt ?? p.updatedAt))
  const day = sold
    ? over
    : (view.legs
        .flatMap((l) => (l.game ? [l.game.sportsDay] : []))
        .sort()
        .at(-1) ?? over)
  return postersOf(
    view,
    formatDay(day, { month: 'short', day: 'numeric', year: 'numeric' }),
  )
}

/** Counts are to the hundredth of a contract. */
const SAME_COUNT = 0.005

/** What cash outs from here are known to have sold. */
const filled = (all: ReadonlyArray<{ filledCount: number | null }>) =>
  all.reduce((n, c) => n + (c.filledCount ?? 0), 0)

const maxIso = (a: string, b: string) =>
  Date.parse(a) >= Date.parse(b) ? a : b
