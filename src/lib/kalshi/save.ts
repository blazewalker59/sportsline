/**
 * Saving a Prediction (CONTEXT.md, "Prediction") for a Kalshi market, with
 * its Legs matched to our Games, Teams and Players. Server only.
 */

import { and, gte } from 'drizzle-orm'
import { markets as fetchMarkets } from './client'
import { gameFor, subjectFor } from './matching'
import { legTitle, rememberMarkets, sqlExcluded } from './markets'
import type { KalshiAccount, KalshiLeg, KalshiMarket } from './client'
import type { CloudflareEnv, Database } from '@/lib/db'
import { predictionLegs, predictions } from '@/lib/db/schema'
import { sealer } from '@/lib/sealed/keys'

export function predictionId(viewerId: string, ticker: string): string {
  return `${viewerId}~${ticker}`
}

/** Save a Prediction for a market, with its Legs (created or refreshed). Exported for scripts and tests. */
export async function savePrediction(
  env: CloudflareEnv,
  account: KalshiAccount,
  db: Database,
  viewerId: string,
  m: KalshiMarket,
  fields: {
    side: 'yes' | 'no'
    contracts: number
    cost: number
    status: 'open' | 'settled' | 'closed'
    result?: 'won' | 'lost' | 'void' | null
    payout?: number | null
    pnl?: number | null
    /** Contracts sold before it settled, if known. */
    sold?: number | null
    settledAt?: string | null
    /** Match Legs to our Games and Players (skipped for old history). */
    match?: boolean
  },
): Promise<void> {
  const id = predictionId(viewerId, m.ticker)
  const combo = (m.mve_selected_legs?.length ?? 0) > 0
  const legs: Array<KalshiLeg> = combo
    ? m.mve_selected_legs!
    : [
        {
          event_ticker: m.event_ticker,
          market_ticker: m.ticker,
          side: fields.side,
        },
      ]
  const legMarkets = combo
    ? await fetchMarkets(
        account,
        legs.map((l) => l.market_ticker),
      )
    : [m]
  await rememberMarkets(db, [m, ...(combo ? legMarkets : [])])
  const byTicker = new Map(legMarkets.map((x) => [x.ticker, x]))
  // Legs on one Game share its lookup (which can sync the League's day).
  const games = new Map<string, ReturnType<typeof gameFor>>()
  const gameOf = (eventTicker: string) => {
    if (!games.has(eventTicker))
      games.set(eventTicker, gameFor(env, account, db, eventTicker))
    return games.get(eventTicker)!
  }
  const rows = await Promise.all(
    legs.map(async (leg, position) => {
      const lm = byTicker.get(leg.market_ticker)
      const { gameId, league } =
        fields.match === false
          ? { gameId: null, league: null }
          : await gameOf(leg.event_ticker)
      const { teamId, playerId } =
        fields.match === false
          ? { teamId: null, playerId: null }
          : await subjectFor(account, db, lm, league, gameId)
      return {
        predictionId: id,
        position,
        marketTicker: leg.market_ticker,
        eventTicker: leg.event_ticker,
        side: leg.side,
        title: legTitle(lm, leg.market_ticker),
        gameId,
        teamId,
        playerId,
      }
    }),
  )
  const s = await sealer(db, viewerId)
  const now = new Date().toISOString()
  // With none sold there's nothing to look for in the fills.
  const sold = {
    sold: fields.sold ?? null,
    reconciledAt: fields.sold === 0 ? now : null,
  }
  const prediction = db
    .insert(predictions)
    .values(
      s.row(predictions, {
        id,
        viewerId,
        marketTicker: m.ticker,
        kind: combo ? 'combo' : 'single',
        side: fields.side,
        // A Combo reads as its Legs: "Washington wins · Not: Taylor 70+…".
        title: combo
          ? legs
              .map(
                (l) =>
                  `${l.side === 'no' ? 'Not: ' : ''}${legTitle(byTicker.get(l.market_ticker), l.market_ticker)}`,
              )
              .join(' · ')
          : legTitle(m, m.ticker),
        contracts: fields.contracts,
        cost: fields.cost,
        status: fields.status,
        result: fields.result ?? null,
        payout: fields.payout ?? null,
        pnl: fields.pnl ?? null,
        ...sold,
        openedAt: now,
        settledAt: fields.settledAt ?? null,
        updatedAt: now,
      }),
    )
    .onConflictDoUpdate({
      target: predictions.id,
      // All but its kind, and when it was made and last alerted about.
      set: {
        title: sqlExcluded('title'),
        side: sqlExcluded('side'),
        contracts: sqlExcluded('contracts'),
        cost: sqlExcluded('cost'),
        status: sqlExcluded('status'),
        result: sqlExcluded('result'),
        payout: sqlExcluded('payout'),
        pnl: sqlExcluded('pnl'),
        sold: sqlExcluded('sold'),
        reconciledAt: sqlExcluded('reconciled_at'),
        settledAt: sqlExcluded('settled_at'),
        updatedAt: sqlExcluded('updated_at'),
      },
    })
  // Nine columns a row: 10 rows stay under D1's 100 bound parameters, so a
  // big Combo saves every Leg in parts.
  const legWrites = []
  for (let i = 0; i < rows.length; i += 10) {
    legWrites.push(
      db
        .insert(predictionLegs)
        .values(s.rows(predictionLegs, rows.slice(i, i + 10)))
        .onConflictDoUpdate({
          target: [predictionLegs.predictionId, predictionLegs.position],
          // Its words are sealed together (docs/adr/0028).
          set: {
            title: sqlExcluded('title'),
            eventTicker: sqlExcluded('event_ticker'),
            side: sqlExcluded('side'),
            gameId: sqlExcluded('game_id'),
            teamId: sqlExcluded('team_id'),
            playerId: sqlExcluded('player_id'),
          },
        }),
    )
  }
  // One batch: the Prediction is never saved without its Legs, and Legs
  // past the end (the market now has fewer) go with it.
  await db.batch([
    prediction,
    ...legWrites,
    db
      .delete(predictionLegs)
      .where(
        and(
          s.is(predictionLegs.predictionId, id),
          gte(predictionLegs.position, rows.length),
        ),
      ),
  ])
}
