/**
 * Matching Kalshi markets to our Games, Teams and Players (cached in
 * kalshi_events / kalshi_targets). Server only.
 */

import { aliasedTable, and, eq, inArray, like, or } from 'drizzle-orm'
import { target as fetchTarget, milestoneFor } from './client'
import {
  findGame,
  kalshiTeamKey,
  leagueOf,
  pickPlayer,
  teamMatches,
  teamOfCode,
  tickerTeamCode,
} from './match'
import { sqlExcluded } from './markets'
import type { KalshiAccount, KalshiMarket } from './client'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { League } from '@/lib/model/types'
import {
  games,
  kalshiEvents,
  kalshiTargets,
  players,
  teams,
} from '@/lib/db/schema'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'
import { syncLeague } from '@/lib/live/schedule'
import { isCollege } from '@/lib/model/types'
import { reportError } from '@/lib/ops/errors'
import { sealer } from '@/lib/sealed/keys'

/** Look again for a Game we couldn't match after this long. */
const RECHECK_MS = 30 * 60_000
/** Store a future Game's schedule this far ahead, to match it early. */
const LOOKAHEAD_DAYS = 10

async function targetName(
  account: KalshiAccount,
  db: Database,
  id: string,
): Promise<{ name: string; league: string | null } | null> {
  const s = await sealer(db, [])
  const cached = s.maybe(
    kalshiTargets,
    await db
      .select()
      .from(kalshiTargets)
      .where(s.is(kalshiTargets.id, id))
      .get(),
  )
  if (cached) return cached
  const t = await fetchTarget(account, id)
  if (!t) return null
  const name = t.type?.endsWith('_player')
    ? [t.details?.first_name, t.details?.last_name].filter(Boolean).join(' ') ||
      (t.name ?? '')
    : kalshiTeamKey(t.name, t.details?.team_name)
  const row = {
    id,
    type: t.type ?? 'unknown',
    name,
    league: t.details?.league ?? null,
  }
  await db
    .insert(kalshiTargets)
    .values(s.row(kalshiTargets, row))
    .onConflictDoNothing()
  return row
}

/** Our Game for a Kalshi event, matching (and remembering) it if we can. */
export async function gameFor(
  env: CloudflareEnv,
  account: KalshiAccount,
  db: Database,
  eventTicker: string,
): Promise<{ gameId: string | null; league: League | null }> {
  const now = Date.now()
  const s = await sealer(db, [])
  let cached = s.maybe(
    kalshiEvents,
    await db
      .select()
      .from(kalshiEvents)
      .where(s.is(kalshiEvents.eventTicker, eventTicker))
      .get(),
  )
  if (cached?.gameId) return { gameId: cached.gameId, league: cached.league }
  if (cached && now - Date.parse(cached.checkedAt) < RECHECK_MS) {
    return { gameId: null, league: cached.league }
  }
  // Read Kalshi's milestone for a new event, and again for one remembered
  // without a League: it may be one we've since learned (college
  // basketball's NCAAMB was unknown until it was added).
  if (!cached || !cached.league) {
    const ms = await milestoneFor(account, eventTicker)
    const [home, away] = await Promise.all([
      ms?.details?.home_team_id
        ? targetName(account, db, ms.details.home_team_id)
        : null,
      ms?.details?.away_team_id
        ? targetName(account, db, ms.details.away_team_id)
        : null,
    ])
    cached = {
      eventTicker,
      milestoneId: ms?.id ?? null,
      league: leagueOf(ms?.details?.league),
      startsAt: ms?.start_date ?? null,
      homeName: home?.name ?? null,
      awayName: away?.name ?? null,
      gameId: null,
      checkedAt: new Date(now).toISOString(),
      // Kept as read before (kalshi/links.ts fills it in when needed).
      seriesTicker: cached?.seriesTicker ?? null,
    }
  }
  let gameId: string | null = null
  const { league, startsAt, homeName, awayName } = cached
  if (league && startsAt && homeName && awayName) {
    const day = sportsDayOf(new Date(startsAt))
    const find = async () => {
      const home = aliasedTable(teams, 'home')
      const away = aliasedTable(teams, 'away')
      const rows = await db
        .select({
          id: games.id,
          startsAt: games.startsAt,
          homeName: home.name,
          awayName: away.name,
        })
        .from(games)
        .innerJoin(home, eq(home.id, games.homeTeamId))
        .innerJoin(away, eq(away.id, games.awayTeamId))
        .where(
          and(
            eq(games.league, league),
            inArray(games.sportsDay, [
              shiftSportsDay(day, -1),
              day,
              shiftSportsDay(day, 1),
            ]),
          ),
        )
      return findGame(rows, { homeKey: homeName, awayKey: awayName, startsAt })
    }
    gameId = await find()
    const ahead = Date.parse(startsAt) - now
    if (!gameId && ahead < LOOKAHEAD_DAYS * 86_400_000) {
      // Not stored yet (a future day, or one never browsed): store that
      // day's schedule for the League, then look again. A college League
      // stores only this Game's candidates, not its whole slate (CONTEXT.md,
      // "Opt-in").
      const ours = (g: { home: { name: string }; away: { name: string } }) =>
        (teamMatches(homeName, g.home.name) &&
          teamMatches(awayName, g.away.name)) ||
        (teamMatches(homeName, g.away.name) &&
          teamMatches(awayName, g.home.name))
      await syncLeague(env, league, day, new Date(now), {
        keep: isCollege(league) ? ours : undefined,
      }).catch((error: unknown) =>
        reportError(env, 'kalshi', error, {
          step: 'schedule',
          league,
          sportsDay: day,
        }),
      )
      gameId = await find()
    }
  }
  const row = { ...cached, gameId, checkedAt: new Date(now).toISOString() }
  await db
    .insert(kalshiEvents)
    .values(s.row(kalshiEvents, row))
    .onConflictDoUpdate({
      target: kalshiEvents.eventTicker,
      set: {
        gameId: sqlExcluded('game_id'),
        checkedAt: sqlExcluded('checked_at'),
        // As read again, when it was remembered without a League.
        milestoneId: sqlExcluded('milestone_id'),
        league: sqlExcluded('league'),
        startsAt: sqlExcluded('starts_at'),
        homeName: sqlExcluded('home_name'),
        awayName: sqlExcluded('away_name'),
      },
    })
  return { gameId, league }
}

/**
 * Our Team or Player a leg's market is about, from its custom strike. A
 * Player is matched by name, and a name two Players share (two NFL Justin
 * Jeffersons) by the Leg's team: the strike's, else the ticker's code
 * (MINJJEFFERSON18), else its Game's two. Still shared: no Player.
 */
export async function subjectFor(
  account: KalshiAccount,
  db: Database,
  m: KalshiMarket | undefined,
  league: League | null,
  gameId: string | null,
): Promise<{ teamId: string | null; playerId: string | null }> {
  const strike = m?.custom_strike ?? {}
  const playerTarget = Object.entries(strike).find(([k]) =>
    k.endsWith('_player'),
  )?.[1]
  const teamTarget = Object.entries(strike).find(([k]) =>
    k.endsWith('_team'),
  )?.[1]
  let playerId: string | null = null
  let teamId: string | null = null
  const game =
    gameId && (teamTarget || playerTarget)
      ? await db
          .select({ home: games.homeTeamId, away: games.awayTeamId })
          .from(games)
          .where(eq(games.id, gameId))
          .get()
      : undefined
  const gameTeams = game
    ? await db
        .select({
          id: teams.id,
          name: teams.name,
          abbreviation: teams.abbreviation,
        })
        .from(teams)
        .where(inArray(teams.id, [game.home, game.away]))
    : []
  if (teamTarget && game) {
    const t = await targetName(account, db, teamTarget)
    if (t)
      teamId = gameTeams.find((x) => teamMatches(t.name, x.name))?.id ?? null
  }
  if (playerTarget && league) {
    const t = await targetName(account, db, playerTarget)
    if (t) {
      const last = t.name.trim().split(/\s+/).at(-1) ?? ''
      // Kalshi's "Jokić" is ESPN's "Jokic": look for the name both ways.
      const plain = last.normalize('NFD').replace(/[\u0300-\u036f]/g, '')
      const rows = await db
        .select({ id: players.id, name: players.name, teamId: players.teamId })
        .from(players)
        .where(
          and(
            eq(players.league, league),
            or(endsWithWord(last), endsWithWord(plain)),
          ),
        )
      const team =
        teamId ??
        (m
          ? teamOfCode(
              tickerTeamCode(m.event_ticker, m.ticker),
              m.event_ticker,
              gameTeams,
            )
          : null)
      playerId = pickPlayer(rows, t.name, {
        team,
        game: gameTeams.map((x) => x.id),
      })
    }
  }
  return { teamId, playerId }
}

/** Players whose name has this word (narrows the exact name comparison). */
function endsWithWord(lastWord: string) {
  // SQLite LIKE is case-insensitive for ASCII.
  return or(eq(players.name, lastWord), like(players.name, `% ${lastWord}%`))
}
