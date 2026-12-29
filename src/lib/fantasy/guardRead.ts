/**
 * Lineup guard's reads and writes (docs/adr/0018): each sync works out who's
 * out from the league data it has just read, so it asks ESPN for nothing
 * more; ESPN's public schedule is read only when someone is. Server only.
 */

import { and, eq, gte, inArray } from 'drizzle-orm'
import { isOut } from './best'
import { proSchedule } from './client'
import { isGuarded, lineupGuard } from './guard'
import { lineupView, ownTeam, slotKind } from './lineup'
import { movePeriods } from './moves'
import { movesEnabled } from './rosterMoves'
import { SPORTS } from './sports'
import type { GuardRead } from './guard'
import type { FantasyLineup } from './lineup'
import type { MatchupView, WireLeague } from './matchup'
import type { FantasySport } from './sports'
import type { Database } from '@/lib/db'
import type { fantasyLeagues } from '@/lib/db/schema'
import { games, lineupChanges, lineupGuards } from '@/lib/db/schema'
import { sportsDayOf } from '@/lib/model/sportsDay'

/** ESPN's start and ours for the same Game are never further apart. */
const SAME_GAME_MS = 90 * 60_000
/** A sync doesn't wait long for the schedule: the next one asks again. */
const SCHEDULE = { attempts: 1, timeoutMs: 5_000 }

/**
 * Leave out Games our own Source says are postponed: ESPN Fantasy's schedule
 * is kept for an hour. Changes the Lineup in place; its Players need teamId.
 */
export async function dropPostponed(
  db: Database,
  sport: FantasySport,
  lineup: FantasyLineup,
): Promise<void> {
  const men = lineup.rows.flatMap((r) =>
    r.player?.teamId && r.player.games?.length ? [r.player] : [],
  )
  const days = [
    ...new Set(
      men.flatMap((p) =>
        p.games!.map((g) => sportsDayOf(new Date(g.startsAt))),
      ),
    ),
  ]
  if (days.length === 0) return
  const off = await db
    .select({
      away: games.awayTeamId,
      home: games.homeTeamId,
      startsAt: games.startsAt,
    })
    .from(games)
    .where(
      and(
        inArray(games.sportsDay, days.slice(0, 20)),
        eq(games.league, SPORTS[sport].league),
        eq(games.status, 'postponed'),
      ),
    )
  if (off.length === 0) return
  for (const p of men)
    p.games = p.games!.filter(
      (g) =>
        !off.some(
          (o) =>
            (o.away === p.teamId || o.home === p.teamId) &&
            Math.abs(Date.parse(o.startsAt) - g.startsAt) < SAME_GAME_MS,
        ),
    )
}

/**
 * Who's out in the league a sync has just read. Null when it can't be told,
 * and what was kept before stands until it's too old to believe.
 */
async function readGuard(
  db: Database,
  row: Pick<typeof fantasyLeagues.$inferSelect, 'viewerId' | 'sport'>,
  input: {
    league: WireLeague
    season: number
    swid: string
    view: MatchupView
    asOf: Date
  },
): Promise<GuardRead | null> {
  const { sport } = row
  const { league, season, view, asOf } = input
  const team = ownTeam(league, input.swid)
  const entries = team?.roster?.entries
  if (!team || !entries || entries.length === 0) return null
  const { current } = movePeriods(league)
  // The rosters are of the period ESPN says they are.
  if (
    league.scoringPeriodId !== undefined &&
    league.scoringPeriodId !== current
  )
    return null
  const men = entries.flatMap((e) => {
    const p = e.playerPoolEntry?.player
    const id = p?.id ?? e.playerId
    return id === undefined || e.lineupSlotId === undefined
      ? []
      : [
          {
            id,
            starts: slotKind(sport, e.lineupSlotId) === 'starter',
            out: isOut(p?.injuryStatus),
            locked: e.playerPoolEntry?.lineupLocked === true,
          },
        ]
  })
  const read: GuardRead = {
    asOf: asOf.toISOString(),
    period: current,
    guard: null,
    starting: men.filter((m) => m.starts).map((m) => m.id),
    out: men.filter((m) => m.out).map((m) => m.id),
  }
  // Nearly every sync ends here, having asked no one anything.
  if (
    !men.some((m) => m.starts && m.out && !m.locked) ||
    !isGuarded(league.settings?.scoringSettings?.scoringType) ||
    !view.opponent
  )
    return read
  if (!(await movesEnabled(db, row.viewerId))) return read
  // Not quickSchedule: one that may be days old isn't good enough here.
  const schedule = await proSchedule(
    sport,
    season,
    asOf.getTime(),
    SCHEDULE,
  ).catch(() => null)
  if (!schedule) return null
  const lineup = await lineupView({
    sport,
    season,
    league,
    team,
    period: current,
    schedule,
    enabled: true,
  })
  const known = new Map(view.mine.lineup.map((p) => [p.espnId, p]))
  for (const { player } of lineup.rows)
    if (player) player.teamId = known.get(player.espnId)?.teamId ?? null
  await dropPostponed(db, sport, lineup)
  const owned = new Map(
    view.mine.lineup.flatMap((p) =>
      p.owned === undefined ? [] : [[p.espnId, p.owned] as const],
    ),
  )
  const guard = lineupGuard(lineup, owned, asOf.getTime())
  return guard === undefined ? null : { ...read, guard }
}

/** Keep what a sync found; a league with nothing wrong never gets a row. */
export async function keepGuard(
  db: Database,
  row: Pick<typeof fantasyLeagues.$inferSelect, 'id' | 'viewerId' | 'sport'>,
  input: Parameters<typeof readGuard>[2],
): Promise<void> {
  const read = await readGuard(db, row, input)
  if (!read) return
  if (read.guard) {
    // They set it here while ESPN was being read: this is how it was before.
    const since = await db
      .select({ id: lineupChanges.id })
      .from(lineupChanges)
      .where(
        and(
          eq(lineupChanges.leagueRowId, row.id),
          eq(lineupChanges.status, 'done'),
          gte(lineupChanges.updatedAt, read.asOf),
        ),
      )
      .limit(1)
      .get()
    if (since) return
    await db
      .insert(lineupGuards)
      .values({ leagueRowId: row.id, read })
      .onConflictDoUpdate({ target: lineupGuards.leagueRowId, set: { read } })
    return
  }
  await db
    .update(lineupGuards)
    .set({ read })
    .where(eq(lineupGuards.leagueRowId, row.id))
}

/**
 * Take what's kept back once the Viewer has set their Lineup here: the next
 * sync says how it stands, and until then nothing is said of it.
 */
export async function clearGuard(db: Database, leagueRowId: string) {
  const row = await db
    .select({ read: lineupGuards.read })
    .from(lineupGuards)
    .where(eq(lineupGuards.leagueRowId, leagueRowId))
    .get()
  if (row?.read.guard)
    await db
      .update(lineupGuards)
      .set({ read: { ...row.read, guard: null } })
      .where(eq(lineupGuards.leagueRowId, leagueRowId))
}
