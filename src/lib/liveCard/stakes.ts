/**
 * What the Viewer has on a card's large Game: the Matchup of theirs with
 * the most Starters in it and how those are doing, then their largest
 * Prediction on it, Leg by Leg. Never an amount of money. Server only.
 */

import { aliasedTable, and, eq, inArray } from 'drizzle-orm'
import { cardLegs, cardStarters, percent } from './legs'
import { cut } from './words'
import type { LegIn } from './legs'
import type { CardStake } from './schema'
import type { Database } from '@/lib/db'
import type { League } from '@/lib/model/types'
import {
  fantasyLeagues,
  games,
  kalshiMarkets,
  players,
  predictionLegs,
  predictions,
  teams,
} from '@/lib/db/schema'
import { bookChance, predictionYesChance } from '@/lib/kalshi/pricing'
import { sealer } from '@/lib/sealed/keys'

export async function readStakes(
  db: Database,
  viewerId: string,
  game: { id: string; teamIds: ReadonlyArray<string>; league: League },
): Promise<Array<CardStake>> {
  const [matchup, prediction] = await Promise.all([
    matchupOn(db, viewerId, game),
    predictionOn(db, viewerId, game.id),
  ])
  return [matchup, prediction].filter((s) => s !== null)
}

async function matchupOn(
  db: Database,
  viewerId: string,
  {
    id: gameId,
    teamIds,
    league,
  }: { id: string; teamIds: ReadonlyArray<string>; league: League },
): Promise<CardStake | null> {
  const s = await sealer(db, viewerId)
  const leagues = s.opened(
    fantasyLeagues,
    await db
      .select({ id: fantasyLeagues.id, matchup: fantasyLeagues.matchup })
      .from(fantasyLeagues)
      .where(
        and(
          eq(fantasyLeagues.viewerId, viewerId),
          eq(fantasyLeagues.enabled, true),
        ),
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
  const row = await db
    .select({ box: games.box })
    .from(games)
    .where(eq(games.id, gameId))
    .get()
  const starters = cardStarters(
    m.mine.lineup.filter((p) => p.teamId && teamIds.includes(p.teamId)),
    league,
    row?.box ?? null,
    !m.categories,
  )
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
    ...(starters.length > 0 && { starters }),
  }
}

async function predictionOn(
  db: Database,
  viewerId: string,
  gameId: string,
): Promise<CardStake | null> {
  const s = await sealer(db, viewerId)
  // An open one before one that's over, then the largest.
  const p = s
    .opened(
      predictions,
      await db
        .selectDistinct({
          id: predictions.id,
          kind: predictions.kind,
          side: predictions.side,
          title: predictions.title,
          marketTicker: predictions.marketTicker,
          status: predictions.status,
          result: predictions.result,
          cost: predictions.cost,
        })
        .from(predictionLegs)
        .innerJoin(predictions, eq(predictions.id, predictionLegs.predictionId))
        .where(
          and(
            s.is(predictionLegs.gameId, gameId, viewerId),
            eq(predictions.viewerId, viewerId),
            inArray(predictions.status, ['open', 'settled']),
          ),
        ),
    )
    .sort((a, b) =>
      a.status === b.status ? b.cost - a.cost : a.status === 'open' ? -1 : 1,
    )
    .at(0)
  if (p === undefined) return null
  const rows = s.opened(
    predictionLegs,
    await db
      .select()
      .from(predictionLegs)
      .where(s.is(predictionLegs.predictionId, p.id))
      .orderBy(predictionLegs.position),
  )
  const tickers = [p.marketTicker, ...rows.map((l) => l.marketTicker)]
  const playerIds = rows.flatMap((l) => l.playerId ?? [])
  const gameIds = rows.flatMap((l) => l.gameId ?? [])
  const away = aliasedTable(teams, 'away')
  const home = aliasedTable(teams, 'home')
  const [marketRows, playerRows, gameRows] = await Promise.all([
    db
      .select()
      .from(kalshiMarkets)
      .where(s.any(kalshiMarkets.ticker, [...new Set(tickers)].slice(0, 90))),
    playerIds.length === 0
      ? []
      : db
          .select({ id: players.id, name: players.name })
          .from(players)
          .where(inArray(players.id, [...new Set(playerIds)].slice(0, 90))),
    db
      .select({ game: games, away, home })
      .from(games)
      .innerJoin(away, eq(away.id, games.awayTeamId))
      .innerJoin(home, eq(home.id, games.homeTeamId))
      .where(inArray(games.id, [...new Set(gameIds)].slice(0, 90))),
  ])
  const markets = new Map(
    s.opened(kalshiMarkets, marketRows).map((m) => [m.ticker, m]),
  )
  const names = new Map(playerRows.map((x) => [x.id, x.name]))
  const legs = rows.map((leg): LegIn => {
    const m = markets.get(leg.marketTicker)
    const g = gameRows.find((r) => r.game.id === leg.gameId)
    return {
      ...leg,
      playerName: names.get(leg.playerId ?? '') ?? null,
      market: m
        ? {
            status: m.status,
            result: m.result,
            floorStrike: m.floorStrike,
            // Prices are only read while it's open.
            yesChance: p.status === 'open' ? bookChance(m) : null,
          }
        : null,
      game: g
        ? {
            id: g.game.id,
            league: g.game.league,
            status: g.game.status,
            score: { away: g.game.awayScore, home: g.game.homeScore },
            awayTeam: g.away,
            homeTeam: g.home,
            box: g.game.box,
          }
        : null,
    }
  })
  const shown = cardLegs(legs, gameId)

  const value = (): string | null => {
    if (p.result === 'won') return 'Won'
    if (p.result === 'lost') return 'Lost'
    if (p.result === 'void') return 'Settled'
    if (p.status !== 'open') return null
    // A paused market's last price isn't a chance, nor is a Combo's on it.
    // One that settled in between has its value, which counts.
    if (shown.all.some((l) => l.state === 'paused')) return null
    const yes = predictionYesChance(
      p.kind,
      markets.get(p.marketTicker),
      legs.map((l, i) => ({
        side: l.side,
        yesChance: l.market?.yesChance ?? null,
        // A count that's there counts before Kalshi settles it.
        result:
          shown.all[i].state === 'hit'
            ? l.side
            : shown.all[i].state === 'missed'
              ? l.side === 'yes'
                ? 'no'
                : 'yes'
              : null,
      })),
    )
    return yes === null ? null : `${percent(p.side === 'yes' ? yes : 1 - yes)}%`
  }
  return {
    kind: 'prediction',
    name: cut(p.title, 28),
    versus: null,
    mine: null,
    theirs: null,
    value: value(),
    url: `/?scope=predictions&prediction=${encodeURIComponent(p.id)}`,
    // Against a whole Combo, its Legs would read the wrong way round.
    ...(shown.legs.length > 0 &&
      !(p.kind === 'combo' && p.side === 'no') && {
        legs: shown.legs,
        moreLegs: shown.moreLegs,
      }),
  }
}
