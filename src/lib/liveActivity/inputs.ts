/**
 * The owner's facts for the Live Activity, read from D1 (docs/adr/0014):
 * the Sports Day's Games (for what's live, and where each Fantasy Starter's
 * Game stands), their open Predictions, Fantasy Matchups and Follows, the
 * same reads the Timeline's Stakes use (src/lib/timeline/stakesRead.ts).
 * Server-only.
 */

import { and, desc, eq, gt, inArray } from 'drizzle-orm'
import { PLAY_FRESH_MS } from './format'
import type { Facts, FantasyEntry, GameEntry } from './candidates'
import type { PlayLine } from './format'
import type { Database } from '@/lib/db'
import type { GameSummary } from '@/lib/model/timeline'
import type { ViewerProfile } from '@/lib/viewer/session'
import { timelineItems } from '@/lib/db/schema'
import { followsGame } from '@/lib/model/timeline'
import { sportsDayOf } from '@/lib/model/sportsDay'
import { readDayGames, readGameSummaries, readItems } from '@/lib/timeline/read'
import { viewerFollowsOf } from '@/lib/timeline/stakesRead'
import { readKalshiConnection, readPredictions } from '@/lib/kalshi/read'
import {
  readEspnConnection,
  readFantasyLeagues,
  readSleeperConnection,
} from '@/lib/fantasy/read'

const isLive = (status: string) => status === 'live' || status === 'delayed'

/** "Waddle" from "Jaylen Waddle". */
const surname = (name: string) => name.split(' ').slice(1).join(' ') || name

function situationLine(g: GameSummary): string | null {
  const d = g.situation?.detail as
    { downDistance?: string | null; strength?: string | null } | undefined
  return d?.downDistance ?? d?.strength ?? null
}

/**
 * Everything the owner might see on the card right now. `extraGameIds`
 * (the focus, a pinned Game) are read even when not on today's slate;
 * `keepFantasy` keeps Matchups read with no Game live (one is the focus or
 * pinned, and its Starters may be between Games).
 */
export async function readFacts(
  db: Database,
  viewer: ViewerProfile,
  now: number,
  extraGameIds: ReadonlyArray<string>,
  keepFantasy = false,
): Promise<Facts> {
  const reader = { db, viewer }
  const sportsDay = sportsDayOf(new Date(now))
  const day = await readDayGames(reader, { sportsDay })
  const missing = extraGameIds.filter((id) => !day.some((g) => g.id === id))
  const games = [
    ...day,
    ...(missing.length ? await readGameSummaries(db, missing) : []),
  ]
  // Nothing on and nothing held: skip the Stakes reads entirely.
  if (
    !games.some((g) => isLive(g.status)) &&
    missing.length === 0 &&
    !keepFantasy
  )
    return { at: now, games: [], fantasy: [] }

  const [kalshi, espn, sleeper, follows] = await Promise.all([
    readKalshiConnection(reader),
    readEspnConnection(reader),
    readSleeperConnection(reader),
    viewerFollowsOf(reader),
  ])
  const [predictions, leagues] = await Promise.all([
    kalshi ? readPredictions(reader, { openOnly: true }) : [],
    espn || sleeper ? readFantasyLeagues(reader) : [],
  ])
  // League Follows cover every Game: they never make one the focus.
  const teamFollows = follows.filter((f) => f.kind !== 'league')
  const onLeagues = leagues.filter((l) => l.enabled && l.matchup)

  const gameEntries: Array<GameEntry> = games
    .filter((g) => isLive(g.status) || extraGameIds.includes(g.id))
    .map((g) => {
      const teamIds = new Set([g.awayTeam.id, g.homeTeam.id])
      const held = predictions.filter(
        (p) => p.status === 'open' && p.legs.some((l) => l.game?.id === g.id),
      )
      const mine = onLeagues.flatMap((l) =>
        l.matchup!.mine.lineup.filter(
          (p) => p.starter && p.teamId && teamIds.has(p.teamId),
        ),
      )
      const theirs = onLeagues.flatMap((l) =>
        (l.matchup!.opponent?.lineup ?? []).filter(
          (p) => p.starter && p.teamId && teamIds.has(p.teamId),
        ),
      )
      return {
        facts: {
          id: g.id,
          league: g.league,
          status: g.status,
          score: g.score,
          segmentLabel: g.situation?.segmentLabel ?? null,
          away: {
            abbreviation: g.awayTeam.abbreviation,
            colors: g.awayTeam.colors ?? null,
          },
          home: {
            abbreviation: g.homeTeam.abbreviation,
            colors: g.homeTeam.colors ?? null,
          },
          situationLine: situationLine(g),
        },
        stake: {
          prediction: held.length > 0,
          mineStarters: mine.length,
          opponentStarters: theirs.length,
          following: followsGame(g, teamFollows),
        },
        lines: {
          predictions: held.map((p) => ({ title: p.title, chance: p.chance })),
          starters: mine.map((p) => ({
            name: surname(p.name),
            points: p.points,
          })),
        },
      }
    })

  const byTeam = new Map<string, string>()
  for (const g of day) {
    byTeam.set(g.awayTeam.id, g.status)
    byTeam.set(g.homeTeam.id, g.status)
  }
  const fantasy: Array<FantasyEntry> = onLeagues.map((l) => {
    const m = l.matchup!
    const starters = [...m.mine.lineup, ...(m.opponent?.lineup ?? [])].filter(
      (p) => p.starter,
    )
    const counts = { inPlay: 0, toGo: 0, done: 0 }
    for (const p of starters) {
      const status = p.teamId ? byTeam.get(p.teamId) : undefined
      if (!status) continue
      if (isLive(status)) counts.inPlay++
      else if (status === 'scheduled') counts.toGo++
      else if (status === 'final') counts.done++
    }
    return {
      facts: {
        leagueRowId: l.id,
        leagueName: m.leagueName || l.name,
        categories: Boolean(m.categories?.length),
        mine: { score: m.mine.score, projected: m.mine.projected },
        opponent: m.opponent
          ? { score: m.opponent.score, projected: m.opponent.projected }
          : null,
        starters: counts,
      },
    }
  })
  return { at: now, games: gameEntries, fantasy }
}

/**
 * The latest Play worth showing in each of these Games, if it's fresh:
 * what LiveGame's signals would have said, for when none came (a restart).
 */
export async function readRecentPlays(
  db: Database,
  gameIds: ReadonlyArray<string>,
  now: number,
): Promise<Record<string, PlayLine>> {
  if (gameIds.length === 0) return {}
  const since = new Date(now - PLAY_FRESH_MS).toISOString()
  const ids = (
    await Promise.all(
      gameIds.map((gameId) =>
        db
          .select({ id: timelineItems.id })
          .from(timelineItems)
          .where(
            and(
              eq(timelineItems.gameId, gameId),
              inArray(timelineItems.significance, ['scoring', 'notable']),
              eq(timelineItems.status, 'active'),
              gt(timelineItems.occurredAt, since),
            ),
          )
          .orderBy(desc(timelineItems.sequence))
          .limit(1)
          .get(),
      ),
    )
  ).flatMap((r) => (r ? [r.id] : []))
  const out: Record<string, PlayLine> = {}
  for (const item of await readItems(db, ids)) {
    if (!item.headline) continue
    out[item.gameId] = {
      id: item.id,
      headline: item.headline,
      text: item.summary,
      at: Date.parse(item.occurredAt),
    }
  }
  return out
}
