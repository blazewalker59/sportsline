/**
 * What the Viewer has on a card's large Game: the Matchup of theirs with
 * the most Starters in it, then their largest Prediction on it. Never an
 * amount of money. Server only.
 */

import { and, desc, eq, inArray } from 'drizzle-orm'
import { cut } from './words'
import type { CardStake } from './schema'
import type { Database } from '@/lib/db'
import {
  fantasyLeagues,
  kalshiMarkets,
  predictionLegs,
  predictions,
} from '@/lib/db/schema'
import { bookChance, predictionYesChance } from '@/lib/kalshi/pricing'

export async function readStakes(
  db: Database,
  viewerId: string,
  game: { id: string; teamIds: ReadonlyArray<string> },
): Promise<Array<CardStake>> {
  const [matchup, prediction] = await Promise.all([
    matchupOn(db, viewerId, game.teamIds),
    predictionOn(db, viewerId, game.id),
  ])
  return [matchup, prediction].filter((s) => s !== null)
}

async function matchupOn(
  db: Database,
  viewerId: string,
  teamIds: ReadonlyArray<string>,
): Promise<CardStake | null> {
  const leagues = await db
    .select({ id: fantasyLeagues.id, matchup: fantasyLeagues.matchup })
    .from(fantasyLeagues)
    .where(
      and(
        eq(fantasyLeagues.viewerId, viewerId),
        eq(fantasyLeagues.enabled, true),
      ),
    )
  let best: { id: string; starters: number } | null = null
  for (const { id, matchup } of leagues) {
    const starters =
      matchup?.mine.lineup.filter(
        (p) => p.starter && p.teamId && teamIds.includes(p.teamId),
      ).length ?? 0
    if (starters > (best?.starters ?? 0)) best = { id, starters }
  }
  const m = leagues.find((l) => l.id === best?.id)?.matchup
  if (!best || !m) return null
  // Points, or in a category league the categories each leads.
  const score = (n: number) => (m.categories ? String(n) : n.toFixed(1))
  return {
    kind: 'fantasy',
    name: cut(m.mine.name, 28),
    versus: m.opponent && cut(m.opponent.name, 28),
    mine: score(m.mine.score),
    theirs: m.opponent && score(m.opponent.score),
    value: null,
    url: `/?scope=fantasy&matchup=${encodeURIComponent(best.id)}`,
  }
}

async function predictionOn(
  db: Database,
  viewerId: string,
  gameId: string,
): Promise<CardStake | null> {
  // An open one before one that's over, then the largest.
  const p = await db
    .selectDistinct({
      id: predictions.id,
      kind: predictions.kind,
      side: predictions.side,
      title: predictions.title,
      ticker: predictions.marketTicker,
      status: predictions.status,
      result: predictions.result,
      cost: predictions.cost,
    })
    .from(predictionLegs)
    .innerJoin(predictions, eq(predictions.id, predictionLegs.predictionId))
    .where(
      and(
        eq(predictionLegs.gameId, gameId),
        eq(predictions.viewerId, viewerId),
        inArray(predictions.status, ['open', 'settled']),
      ),
    )
    .orderBy(predictions.status, desc(predictions.cost))
    .limit(1)
    .get()
  if (!p) return null
  const legs = await db
    .select({ side: predictionLegs.side, ticker: predictionLegs.marketTicker })
    .from(predictionLegs)
    .where(eq(predictionLegs.predictionId, p.id))
  const markets = new Map(
    (
      await db
        .select()
        .from(kalshiMarkets)
        .where(
          inArray(
            kalshiMarkets.ticker,
            [p.ticker, ...legs.map((l) => l.ticker)].slice(0, 90),
          ),
        )
    ).map((m) => [m.ticker, m]),
  )
  return {
    kind: 'prediction',
    name: cut(p.title, 28),
    versus: null,
    mine: null,
    theirs: null,
    value: value(),
    url: `/?scope=predictions&prediction=${encodeURIComponent(p.id)}`,
  }

  function value(): string | null {
    if (p!.result === 'won') return 'Won'
    if (p!.result === 'lost') return 'Lost'
    if (p!.status !== 'open') return null
    const yes = predictionYesChance(
      p!.kind,
      markets.get(p!.ticker),
      legs.map((l) => {
        const m = markets.get(l.ticker)
        return {
          side: l.side,
          yesChance: m ? bookChance(m) : null,
          result: m?.result,
        }
      }),
    )
    if (yes === null) return null
    return `${Math.round((p!.side === 'yes' ? yes : 1 - yes) * 100)}%`
  }
}
