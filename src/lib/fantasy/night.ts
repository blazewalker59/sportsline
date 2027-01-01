/**
 * What each Matchup stood at when a Sports Day began and when it ended, for
 * Last night (src/lib/lastNight). Written by every sync, since the score
 * points a race keeps are points leagues' only and go when a matchup turns.
 * Server only.
 */

import { and, eq, lt, lte } from 'drizzle-orm'
import { viewerOf } from './leagueRow'
import { SPORTS } from './sports'
import type { MatchupView } from './matchup'
import type { NightScore } from '@/lib/db/schema'
import type { Database } from '@/lib/db'
import { fantasyNights, games } from '@/lib/db/schema'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'
import { sealer } from '@/lib/sealed/keys'

const KEEP_DAYS = 7
/** A reading this long after the last one may have missed some of a night. */
const GAP_MS = 45 * 60_000

export function nightScore(
  view: MatchupView & { opponent: NonNullable<MatchupView['opponent']> },
): NightScore {
  return {
    mine: view.mine.score,
    opponent: view.opponent.score,
    ...(view.ties !== undefined && { ties: view.ties }),
    ...(view.categories && {
      categories: view.categories.map((c) => ({
        label: c.label,
        mine: c.mine,
        opponent: c.opponent,
        leader: c.leader,
      })),
    }),
  }
}

export async function recordNight(
  db: Database,
  leagueRowId: string,
  view: MatchupView,
  now: number = Date.now(),
): Promise<void> {
  const { opponent } = view
  if (!opponent) return
  const sportsDay = sportsDayOf(new Date(now))
  const at = new Date(now).toISOString()
  const after = nightScore({ ...view, opponent })
  const s = await sealer(db, viewerOf(leagueRowId))
  const day = and(
    s.is(fantasyNights.leagueRowId, leagueRowId),
    eq(fantasyNights.sportsDay, sportsDay),
  )
  const last = await db
    .select({
      matchupPeriod: fantasyNights.matchupPeriod,
      readAt: fantasyNights.readAt,
    })
    .from(fantasyNights)
    .where(day)
    .get()
  const names = { mineName: view.mine.name, opponentName: opponent.name }
  if (last) {
    if (last.matchupPeriod === view.matchupPeriod)
      await db
        .update(fantasyNights)
        .set(
          s.set(
            fantasyNights,
            { leagueRowId, sportsDay },
            { after, readAt: at, ...names },
          ),
        )
        .where(day)
    // The next matchup is up before the day is out: this one ended at the
    // last score read, if that was just now.
    else if (now - Date.parse(last.readAt) < GAP_MS)
      await db.update(fantasyNights).set({ readAt: at }).where(day)
    return
  }
  const begun = await db
    .select({ id: games.id })
    .from(games)
    .where(
      and(
        eq(games.sportsDay, sportsDay),
        eq(games.league, SPORTS[view.sport].league),
        lte(games.startsAt, at),
      ),
    )
    .limit(1)
    .get()
  // First read mid-night at 0–0: next week's, turned over already. Not this
  // night's to keep.
  if (begun && after.mine === 0 && after.opponent === 0 && !after.ties) return
  await db.batch([
    db
      .insert(fantasyNights)
      .values(
        s.row(fantasyNights, {
          leagueRowId,
          sportsDay,
          matchupPeriod: view.matchupPeriod,
          ...names,
          before: begun ? null : after,
          after,
          readAt: at,
        }),
      )
      .onConflictDoNothing(),
    db
      .delete(fantasyNights)
      .where(
        and(
          s.is(fantasyNights.leagueRowId, leagueRowId),
          lt(fantasyNights.sportsDay, shiftSportsDay(sportsDay, -KEEP_DAYS)),
        ),
      ),
  ])
}
