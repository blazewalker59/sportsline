/**
 * Last night (CONTEXT.md): what the last finished Sports Day came to for a
 * Viewer, as a plain function of (Viewer, now). Shared by the web's server
 * function (./server) and `GET /api/v1/last-night` (docs/adr/0013). Only
 * what's stored: nothing here calls Kalshi or a Fantasy provider. Server
 * only.
 */

import { and, asc, eq, inArray, isNotNull, isNull, ne, sql } from 'drizzle-orm'
import { z } from 'zod'
import { decidingPlay } from './moments'
import type { NightScore } from '@/lib/db/schema'
import type { LegView, PredictionView } from '@/lib/kalshi/read'
import type {
  lastNightDismissedSchema,
  lastNightSchema,
} from '@/lib/api/schemasExtras'
import type { ViewerContext } from '@/lib/viewer/context'
import type { Sealer } from '@/lib/sealed/sealer'
import {
  fantasyLeagues,
  fantasyNights,
  games,
  kalshiAccounts,
  predictionLegs,
  predictions,
  timelineItems,
  viewerSettings,
} from '@/lib/db/schema'
import { inChunks } from '@/lib/kalshi/inChunks'
import { multiplier, posterLeg, winnings } from '@/lib/kalshi/poster'
import { readPredictions } from '@/lib/kalshi/read'
import { byLeagueOrder } from '@/lib/fantasy/leagueRow'
import { toTimelineItem } from '@/lib/live/rows'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'
import { sealer } from '@/lib/sealed/keys'
import { formatNumber, isDay, startOfDay } from '@/lib/time/format'
import { itemSummary, scoringHeadline } from '@/lib/timeline/chat'
import { inJson } from '@/lib/timeline/coverage'

export type LastNight = z.output<typeof lastNightSchema>
type Row = NonNullable<LastNight['predictions']>['rows'][number]
type Ctx = Pick<ViewerContext, 'db' | 'viewer'>

const HOUR_MS = 3_600_000
const MOMENTS_SHOWN = 4
/** Scores read this long before the day was out may miss its last Games. */
const READ_WITHIN_MS = 3 * HOUR_MS

/** When a Sports Day begins: 6am Eastern. */
const dayStart = (day: string) =>
  startOfDay(day, 'America/New_York').getTime() + 6 * HOUR_MS

export const cents = (n: number) => Math.round(n * 100) / 100

const dollars = (n: number) =>
  `$${formatNumber(Math.abs(n), { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`

export const signedDollars = (n: number) =>
  `${n < 0 ? '−' : n > 0 ? '+' : ''}${dollars(n)}`

/**
 * The night a Prediction belongs to: its last Game that had begun when it
 * settled, since Kalshi can settle the next morning, and a Combo is lost
 * before its later Games. Without one, or sold, when that was.
 */
export function nightOf(
  p: Pick<PredictionView, 'status' | 'settledAt' | 'legs'>,
): string | null {
  if (!p.settledAt) return null
  const at = p.settledAt
  const settled = sportsDayOf(new Date(at))
  if (p.status === 'closed') return settled
  const last = p.legs
    .flatMap((l) =>
      l.game && Date.parse(l.game.startsAt) <= Date.parse(at)
        ? [l.game.sportsDay]
        : [],
    )
    .sort()
    .at(-1)
  return last ?? settled
}

/** "Boston over MIL", "Tatum 25+ points", "5-leg combo". */
function titleOf(p: PredictionView): string {
  if (p.kind === 'combo' || p.legs.length !== 1)
    return p.legs.length > 1 ? `${p.legs.length}-leg combo` : p.title
  const { name, detail } = posterLeg(p.legs[0])
  if (!detail) return name
  return / at /.test(detail) ? `${name}, ${detail}` : `${name} ${detail}`
}

/** A Player who fell short: "24, 1 short". */
function shortOf(leg: LegView): string | null {
  const at = leg.progress
  if (leg.status !== 'lost' || leg.side === 'no' || !at || at.margin)
    return null
  if (leg.game?.status !== 'final' || at.current >= at.target) return null
  return `${at.current}, ${formatNumber(at.target - at.current)} short`
}

export function rowOf(p: PredictionView): Row | null {
  if (p.pnl === null) return null
  const won = winnings(p)
  const legs = p.legs.filter((l) => l.status === 'won').length
  // A Combo is lost at its first lost Leg: the rest may have no result yet.
  const known = p.legs.every((l) => l.status !== 'pending')
  const more =
    p.kind === 'combo' && p.result === 'lost'
      ? known
        ? `${legs} of ${p.legs.length} legs`
        : null
      : p.kind === 'combo' && won
        ? multiplier(won)
        : p.legs.length === 1
          ? shortOf(p.legs[0])
          : null
  return {
    id: p.id,
    title: titleOf(p),
    note: [`${dollars(p.cost)} in`, more].filter(Boolean).join(' · '),
    outcome:
      p.status === 'closed'
        ? 'Sold'
        : p.result === 'won'
          ? 'Won'
          : p.result === 'lost'
            ? 'Lost'
            : 'Void',
    pnl: cents(p.pnl),
  }
}

export async function readLastNight(
  { db, viewer }: Ctx,
  now: number = Date.now(),
): Promise<LastNight> {
  const today = sportsDayOf(new Date(now))
  const sportsDay = shiftSportsDay(today, -1)
  const from = dayStart(sportsDay)
  const to = dayStart(today)
  const s = await sealer(db, viewer.id)
  const [kalshi, listed, kept, over, unpriced, first, settings] =
    await Promise.all([
      db
        .select({ id: kalshiAccounts.viewerId })
        .from(kalshiAccounts)
        .where(eq(kalshiAccounts.viewerId, viewer.id))
        .get(),
      db
        .select({
          id: fantasyLeagues.id,
          name: fantasyLeagues.name,
          position: fantasyLeagues.position,
        })
        .from(fantasyLeagues)
        .where(
          and(
            eq(fantasyLeagues.viewerId, viewer.id),
            eq(fantasyLeagues.enabled, true),
          ),
        ),
      db
        .select({ night: fantasyNights })
        .from(fantasyNights)
        .innerJoin(
          fantasyLeagues,
          eq(fantasyLeagues.id, fantasyNights.leagueRowId),
        )
        .where(
          and(
            eq(fantasyLeagues.viewerId, viewer.id),
            eq(fantasyNights.sportsDay, sportsDay),
          ),
        ),
      readPredictions(
        { db, viewer },
        { overSince: new Date(from).toISOString() },
      ),
      anyUnpriced(db, s, viewer.id, sportsDay),
      db
        .select({ startsAt: games.startsAt })
        .from(games)
        .where(and(eq(games.sportsDay, today), ne(games.status, 'postponed')))
        .orderBy(asc(games.startsAt))
        .limit(1)
        .get(),
      db
        .select({ dismissed: viewerSettings.lastNightDismissed })
        .from(viewerSettings)
        .where(eq(viewerSettings.viewerId, viewer.id))
        .get(),
    ])

  const night = over
    .filter((p) => nightOf(p) === sportsDay)
    .flatMap((p) => {
      const row = rowOf(p)
      return row ? [{ p, row }] : []
    })
    .sort((a, b) => Math.abs(b.row.pnl) - Math.abs(a.row.pnl))
  const leagues = s.opened(fantasyLeagues, listed).sort(byLeagueOrder)
  const nights = new Map(
    kept.map((k) => {
      const n = s.open(fantasyNights, k.night)
      return [n.leagueRowId, n]
    }),
  )
  const matchups = leagues.flatMap((l) => {
    const n = nights.get(l.id)
    if (!n || Date.parse(n.readAt) < to - READ_WITHIN_MS) return []
    return [
      {
        leagueId: l.id,
        league: l.name,
        mine: { name: n.mineName, score: n.after.mine },
        opponent: { name: n.opponentName, score: n.after.opponent },
        was: n.before && { mine: n.before.mine, opponent: n.before.opponent },
        moved: n.before && !sameScore(n.before, n.after),
        categories: n.after.categories ?? null,
      },
    ]
  })
  const noon = startOfDay(today, 'America/New_York').getTime() + 12 * HOUR_MS
  return {
    sportsDay,
    eventful: night.length > 0 || matchups.some((m) => m.moved),
    dismissed: (settings?.dismissed ?? '') >= sportsDay,
    cardUntil: new Date(
      Math.min(noon, first ? Date.parse(first.startsAt) : noon),
    ).toISOString(),
    predictions: kalshi
      ? {
          total: unpriced
            ? null
            : cents(night.reduce((sum, n) => sum + n.row.pnl, 0)),
          won: night.filter((n) => n.row.outcome === 'Won').length,
          lost: night.filter((n) => n.row.outcome === 'Lost').length,
          staked: cents(night.reduce((sum, n) => sum + n.p.cost, 0)),
          rows: night.map((n) => n.row),
        }
      : null,
    matchups: leagues.length > 0 ? matchups : null,
    moments: await readMoments(db, night),
  }
}

/** Sold, and Kalshi hasn't said for how much: the total can't be known. */
async function anyUnpriced(
  db: Ctx['db'],
  s: Sealer,
  viewerId: string,
  sportsDay: string,
): Promise<boolean> {
  const legs = await db
    .select({
      predictionId: predictionLegs.predictionId,
      position: predictionLegs.position,
      gameId: predictionLegs.gameId,
    })
    .from(predictions)
    .innerJoin(predictionLegs, eq(predictionLegs.predictionId, predictions.id))
    .where(
      and(
        eq(predictions.viewerId, viewerId),
        ne(predictions.status, 'open'),
        isNull(predictions.pnl),
        isNotNull(predictionLegs.gameId),
      ),
    )
  if (legs.length === 0) return false
  // Read apart: a sealed id can't be joined to our Games.
  const gameIds = s.opened(predictionLegs, legs).flatMap((l) => l.gameId ?? [])
  const game = await db
    .select({ id: games.id })
    .from(games)
    .where(
      and(
        inJson(games.id, [...new Set(gameIds)]),
        eq(games.sportsDay, sportsDay),
      ),
    )
    .limit(1)
    .get()
  return game !== undefined
}

const sameScore = (a: NightScore, b: NightScore) =>
  a.mine === b.mine &&
  a.opponent === b.opponent &&
  JSON.stringify(a.categories) === JSON.stringify(b.categories)

/** One play a Prediction, for the ones that moved the most money. */
async function readMoments(
  db: Ctx['db'],
  night: ReadonlyArray<{ p: PredictionView; row: Row }>,
): Promise<LastNight['moments']> {
  // A won one turned on whichever Leg came in last; a lost one on its lost.
  const told = night
    .filter(({ p }) => p.status === 'settled' && p.result !== 'void')
    .slice(0, 2 * MOMENTS_SHOWN)
    .map(({ p, row }) => ({
      won: p.result === 'won',
      row,
      legs: p.legs.filter((l) => l.status === p.result && l.game),
    }))
  const gameIds = [
    ...new Set(told.flatMap((t) => t.legs.map((l) => l.game!.id))),
  ]
  const plays = await inChunks(gameIds, (part) =>
    db
      .select()
      .from(timelineItems)
      .where(
        and(
          inArray(timelineItems.gameId, part),
          eq(timelineItems.kind, 'play'),
          eq(timelineItems.significance, 'scoring'),
          eq(timelineItems.status, 'active'),
        ),
      )
      .orderBy(timelineItems.gameId, timelineItems.sequence),
  )
  const seen = new Set<string>()
  const moments: Array<LastNight['moments'][number] & { at: string }> = []
  for (const { won, row, legs } of told) {
    const turned = legs
      .flatMap((leg) => {
        const play = decidingPlay(
          leg,
          plays.filter((s) => s.gameId === leg.game!.id),
        )
        return play ? [{ play, game: leg.game! }] : []
      })
      .sort((a, b) => a.play.occurredAt.localeCompare(b.play.occurredAt))
    const found = won ? turned.at(-1) : turned[0]
    if (!found || seen.has(found.play.id)) continue
    seen.add(found.play.id)
    const { play, game } = found
    const item = toTimelineItem(play, game.awayTeam, game.homeTeam)
    const team = item.side === 'home' ? game.homeTeam : game.awayTeam
    const home = play.homeScore > play.awayScore
    const score = home
      ? `${game.homeTeam.abbreviation} ${play.homeScore}–${play.awayScore}`
      : `${game.awayTeam.abbreviation} ${play.awayScore}–${play.homeScore}`
    moments.push({
      id: play.id,
      at: play.occurredAt,
      team: team.abbreviation,
      color: team.colors?.primary ?? null,
      when: play.segmentLabel,
      headline: `${itemSummary(item) ?? scoringHeadline(item)}. ${score}`,
      line: `${row.title} ${signedDollars(row.pnl)}`,
    })
    if (moments.length === MOMENTS_SHOWN) break
  }
  return moments
    .sort((a, b) => a.at.localeCompare(b.at))
    .map(({ at: _, ...m }) => m)
}

export const lastNightInput = z.object({
  sportsDay: z.string().refine(isDay, 'Not a day'),
})

/** Put a night's card away, on every device. Never back to an earlier one. */
export async function dismissLastNight(
  { db, viewer }: Ctx,
  { sportsDay }: z.output<typeof lastNightInput>,
  now: number = Date.now(),
): Promise<z.output<typeof lastNightDismissedSchema>> {
  // A day that isn't over can't have been shown.
  const latest = shiftSportsDay(sportsDayOf(new Date(now)), -1)
  const day = sportsDay < latest ? sportsDay : latest
  await db
    .insert(viewerSettings)
    .values({ viewerId: viewer.id, lastNightDismissed: day })
    .onConflictDoUpdate({
      target: viewerSettings.viewerId,
      set: {
        lastNightDismissed: sql`max(coalesce(${viewerSettings.lastNightDismissed}, ''), ${day})`,
      },
    })
  return { sportsDay: day }
}
