/**
 * Finding Big nights (CONTEXT.md, "Big night"; docs/adr/0021) for one
 * Viewer, after each of their ESPN syncs: the live box scores already
 * stored say who might be having one, then ESPN is asked about those few
 * Players in each league, and about every card still up. Nothing is sent
 * to ESPN but reads. Server only.
 */

import { and, eq, gt, gte, inArray, or } from 'drizzle-orm'
import {
  CARDS_A_NIGHT,
  DISMISSED_MS,
  alertText,
  bigNight,
  couldBeBig,
  figuresOf,
  leaguePoints,
  linesOf,
  sportsOn,
} from './bigNight'
import { cardUntil } from './bigNightRead'
import { playersNow } from './client'
import { readEspnAvailable } from './freeAgents'
import { byLeagueOrder } from './leagueRow'
import { movesEnabled } from './rosterMoves'
import { SPORTS } from './sports'
import { attachNextGames, attachOurs, loadSession } from './sync'
import type { BigNightSport, Line } from './bigNight'
import type { AvailablePlayer, WireAvailable } from './freeAgents'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { Sealer } from '@/lib/sealed/sealer'
import { dbFromD1 } from '@/lib/db'
import {
  fantasyBigNights,
  fantasyLeagues,
  gameIsLive,
  games,
  sourceIds,
} from '@/lib/db/schema'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'
import { reportError } from '@/lib/ops/errors'
import { sealer } from '@/lib/sealed/keys'

type Env = Pick<
  CloudflareEnv,
  'DB' | 'ESPN_ENCRYPTION_KEY' | 'BIG_NIGHT_SPORTS'
>
type League = typeof fantasyLeagues.$inferSelect
type Session = NonNullable<Awaited<ReturnType<typeof loadSession>>>

/** A Game just over is still looked at: its last plays may not have been. */
const JUST_OVER_MS = 30 * 60_000

interface Candidate {
  gameId: string
  sportsDay: string
  playerId: string
  espnId: number
  line: Line
}

/** Who might be having a Big night in the Games on now, by our box scores. */
async function candidates(
  db: Database,
  sport: BigNightSport,
  now: Date,
): Promise<Array<Candidate>> {
  const { league, playerSource } = SPORTS[sport]
  const rows = await db
    .select({
      id: games.id,
      sportsDay: games.sportsDay,
      status: games.status,
      away: games.awayScore,
      home: games.homeScore,
      situation: games.situation,
      box: games.box,
    })
    .from(games)
    .where(
      and(
        eq(games.league, league),
        gte(games.sportsDay, shiftSportsDay(sportsDayOf(now), -1)),
        or(
          gameIsLive,
          and(
            eq(games.status, 'final'),
            gt(
              games.updatedAt,
              new Date(now.getTime() - JUST_OVER_MS).toISOString(),
            ),
          ),
        ),
      ),
    )
  const found = rows.flatMap((g) => {
    if (!g.box) return []
    const late =
      g.status === 'final' ||
      /^(Q4|\d*OT)/.test(g.situation?.segmentLabel ?? '')
    return linesOf(sport, g.box)
      .filter((l) =>
        couldBeBig(sport, l.line, {
          score: { away: g.away, home: g.home },
          late,
        }),
      )
      .map((l) => ({ ...l, gameId: g.id, sportsDay: g.sportsDay }))
  })
  if (found.length === 0 || !playerSource) return []
  const ids = await db
    .select({ id: sourceIds.internalId, sourceId: sourceIds.sourceId })
    .from(sourceIds)
    .where(
      and(
        eq(sourceIds.entity, 'player'),
        eq(sourceIds.source, playerSource),
        // Never near D1's limit: a night has a few dozen at most.
        inArray(
          sourceIds.internalId,
          found.slice(0, 80).map((f) => f.playerId),
        ),
      ),
    )
  const espn = new Map(ids.map((r) => [r.id, Number(r.sourceId)]))
  return found.flatMap((f) => {
    const espnId = espn.get(f.playerId)
    return espnId ? [{ ...f, espnId }] : []
  })
}

type Card = typeof fantasyBigNights.$inferSelect

/** Ask ESPN about a league's cards and candidates, and keep the answer. */
async function checkLeague(
  db: Database,
  s: Sealer,
  session: Session,
  row: League & { sport: BigNightSport },
  cards: ReadonlyArray<Card>,
  hopefuls: ReadonlyArray<Candidate>,
  now: Date,
): Promise<
  Array<{ candidate: Candidate; card: typeof fantasyBigNights.$inferInsert }>
> {
  const ids = [...new Set([...cards, ...hopefuls].map((c) => c.espnId))]
  if (ids.length === 0) return []
  const at = now.toISOString()
  const { players, period } = await playersNow(
    session,
    row.sport,
    row.season,
    row.leagueId,
    ids,
    row.matchup?.scoringPeriod ?? null,
  )
  const wire = new Map<number, WireAvailable>()
  for (const e of players) {
    const id = e.player?.id ?? e.id
    if (id !== undefined) wire.set(id, e)
  }
  const free = new Map(
    readEspnAvailable(players, {
      sport: row.sport,
      season: row.season,
      categories: row.matchup?.categories ?? null,
    }).players.map((p) => [p.espnId, p]),
  )
  // Free only by ESPN's word: no status isn't an answer.
  const isFree = (e: WireAvailable) =>
    (e.status === 'FREEAGENT' || e.status === 'WAIVERS') &&
    free.has(e.player?.id ?? e.id ?? 0)

  for (const card of cards) {
    const e = wire.get(card.espnId)
    // Not answered about: the card goes by itself once it's unchecked.
    if (!e) continue
    if (!isFree(e)) {
      if (e.status === 'ONTEAM' || (e.onTeamId ?? 0) > 0)
        await db
          .update(fantasyBigNights)
          .set({ goneAt: at })
          .where(s.is(fantasyBigNights.id, card.id))
      continue
    }
    const points =
      card.night.points === null || !e.player
        ? null
        : leaguePoints(e.player, period)
    // Tomorrow's line is another Game's: only the night's own counts.
    const sameNight = card.sportsDay === sportsDayOf(now)
    await db
      .update(fantasyBigNights)
      .set(
        s.set(
          fantasyBigNights,
          { id: card.id, viewerId: card.viewerId },
          {
            checkedAt: at,
            player: {
              ...card.player,
              waivers: e.status === 'WAIVERS',
              injury: free.get(card.espnId)?.injury ?? null,
            },
            ...(points !== null && sameNight
              ? { night: { ...card.night, points } }
              : {}),
          },
        ),
      )
      .where(s.is(fantasyBigNights.id, card.id))
  }

  const found: Array<{
    candidate: Candidate
    player: AvailablePlayer
    night: Card['night']
  }> = []
  for (const candidate of hopefuls) {
    const e = wire.get(candidate.espnId)
    const player = free.get(candidate.espnId)
    if (!e?.player || !player || !isFree(e)) continue
    const night = bigNight(row.sport, candidate.line, e.player, {
      season: row.season,
      period,
      categories: Boolean(row.matchup?.categories),
    })
    if (night) found.push({ candidate, player, night })
  }
  if (found.length === 0) return []
  const people = found.map((f) => f.player)
  await Promise.all([
    attachOurs(db, row, people),
    attachNextGames(row, people, now.getTime()),
  ])
  return found.map(({ candidate, player, night }) => ({
    candidate,
    card: {
      id: `${row.id}:${candidate.gameId}:${candidate.espnId}`,
      viewerId: row.viewerId,
      leagueRowId: row.id,
      gameId: candidate.gameId,
      sportsDay: candidate.sportsDay,
      espnId: candidate.espnId,
      playerId: candidate.playerId,
      player,
      night,
      alert: alertText(
        player.name,
        row.name,
        player.waivers,
        figuresOf(row.sport, candidate.line, night),
      ),
      foundAt: at,
      checkedAt: at,
    },
  }))
}

/**
 * Bring a Viewer's Big nights up to date. One card per Player a night, in
 * the first of their leagues where the Player's available, and
 * `CARDS_A_NIGHT` in all.
 */
export async function syncBigNights(
  env: Env,
  viewerId: string,
  now = new Date(),
): Promise<number> {
  const on = sportsOn(env.BIG_NIGHT_SPORTS)
  if (on.size === 0) return 0
  const db = dbFromD1(env.DB)
  if (!(await movesEnabled(db, viewerId))) return 0
  const s = await sealer(db, viewerId)
  const rows = s
    .opened(
      fantasyLeagues,
      await db
        .select()
        .from(fantasyLeagues)
        .where(
          and(
            eq(fantasyLeagues.viewerId, viewerId),
            eq(fantasyLeagues.provider, 'espn'),
            eq(fantasyLeagues.enabled, true),
          ),
        ),
    )
    .sort(byLeagueOrder)
  const leagues = rows.filter(
    (r): r is League & { sport: BigNightSport } =>
      // Without a team in it there's nobody to add them to.
      (on as Set<string>).has(r.sport) && r.teamId !== null,
  )
  if (leagues.length === 0) return 0

  const kept = s.opened(
    fantasyBigNights,
    await db
      .select()
      .from(fantasyBigNights)
      .where(
        and(
          eq(fantasyBigNights.viewerId, viewerId),
          gte(fantasyBigNights.sportsDay, shiftSportsDay(sportsDayOf(now), -8)),
        ),
      ),
  )
  const up = kept.filter(
    (c) => !c.goneAt && !c.dismissedAt && now < cardUntil(c.sportsDay),
  )
  const bySport = new Map<BigNightSport, Array<Candidate>>()
  for (const sport of new Set(leagues.map((l) => l.sport)))
    bySport.set(sport, await candidates(db, sport, now))

  // Shown tonight or not, a card found counts towards the night's few.
  const nights = new Map<string, number>()
  const shownTonight = new Set<string>()
  for (const c of kept) {
    if (!c.goneAt) {
      nights.set(c.sportsDay, (nights.get(c.sportsDay) ?? 0) + 1)
      shownTonight.add(`${c.sportsDay}:${c.playerId}`)
    }
  }
  const dismissed = new Set(
    kept
      .filter(
        (c) =>
          c.dismissedAt &&
          now.getTime() - Date.parse(c.dismissedAt) < DISMISSED_MS,
      )
      .map((c) => `${c.leagueRowId}:${c.espnId}`),
  )
  const had = new Set(kept.map((c) => c.id))
  let made = 0
  let session: Session | null | undefined
  for (const row of leagues) {
    const cards = up.filter((c) => c.leagueRowId === row.id)
    const rostered = new Set(
      (row.rosters?.teams ?? []).flatMap((t) => t.players.map((p) => p.espnId)),
    )
    const hopefuls = (bySport.get(row.sport) ?? []).filter(
      (c) =>
        // Kept about hourly: someone dropped since waits for the next.
        !rostered.has(c.espnId) &&
        !dismissed.has(`${row.id}:${c.espnId}`) &&
        !had.has(`${row.id}:${c.gameId}:${c.espnId}`) &&
        !shownTonight.has(`${c.sportsDay}:${c.playerId}`) &&
        (nights.get(c.sportsDay) ?? 0) < CARDS_A_NIGHT,
    )
    if (cards.length === 0 && hopefuls.length === 0) continue
    session ??= await loadSession(env, viewerId)
    if (!session) return made
    try {
      const found = await checkLeague(db, s, session, row, cards, hopefuls, now)
      // The furthest past their normal first, when there are too many.
      found.sort(
        (a, b) =>
          defaultGap(b.card.night, b.candidate) -
          defaultGap(a.card.night, a.candidate),
      )
      for (const { candidate, card } of found) {
        const tonight = nights.get(candidate.sportsDay) ?? 0
        if (tonight >= CARDS_A_NIGHT) continue
        await db
          .insert(fantasyBigNights)
          .values(s.row(fantasyBigNights, card))
          .onConflictDoNothing()
        nights.set(candidate.sportsDay, tonight + 1)
        shownTonight.add(`${candidate.sportsDay}:${candidate.playerId}`)
        made++
      }
    } catch (error) {
      // One league ESPN won't answer about never holds back the next.
      await reportError(env, 'espn', error, { viewerId, step: 'big-night' })
    }
  }
  return made
}

const defaultGap = (night: Card['night'], c: Candidate): number =>
  (night.points ?? c.line[0] ?? 0) / Math.max(1, night.normal.points)
