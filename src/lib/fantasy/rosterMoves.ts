/**
 * A Viewer's roster moves in an ESPN league (docs/adr/0010), made only
 * when they confirm one on the league's page: what the move sheet offers,
 * and sending a move once, with its outcome kept. A move with no answer,
 * or a claim waiting on waivers, settles at the league's next sync
 * (settleMoves in fantasy/sync.ts). Server only.
 */

import { and, desc, eq, gt } from 'drizzle-orm'
import { z } from 'zod'
import { bracedSwid, leagueRosters, postMove, quickSchedule } from './client'
import { myTeamId } from './matchup'
import {
  MOVES_PER_HOUR,
  STUCK_MS,
  budgetOf,
  checkMove,
  landingChangedText,
  moveBody,
  movePeriods,
  readMoveReply,
  rosteredBy,
} from './moves'
import { landing } from './lineup'
import { loadSession } from './sync'
import type { moveOptionsSchema, rosterPlayerSchema } from '@/lib/api/schemas'
import type {
  FantasyMove,
  LandsOn,
  MoveBudget,
  MoveKind,
  MovePlayer,
} from './moves'
import type { WireProSchedule } from './proSchedule'
import type { Device } from '@/lib/agents/tokens'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { fantasyLeagues } from '@/lib/db/schema'
import { dbFromD1 } from '@/lib/db'
import { espnAccounts, fantasyMoves } from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'
import { sportsDayOf } from '@/lib/model/sportsDay'
import { sealer } from '@/lib/sealed/keys'
import { LandingChanged, TryAgain, UserError } from '@/lib/userError'

type LeagueRow = typeof fantasyLeagues.$inferSelect
type Env = Pick<CloudflareEnv, 'DB' | 'ESPN_ENCRYPTION_KEY'>

/** One of the Viewer's Players, as the move sheet offers them to drop. */
export type RosterPlayer = z.output<typeof rosterPlayerSchema>

/** What a league's move sheet needs. */
export type MoveOptions = z.output<typeof moveOptionsSchema>

/** How many of a league's moves the Players tab lists. */
const MOVES_SHOWN = 8

/** A kept move's landing, now that its day may have come. */
export function landedBy(lands: LandsOn | null, now: Date): LandsOn | null {
  return lands?.date && lands.date <= sportsDayOf(now)
    ? { ...lands, isNow: true }
    : lands
}

function moveOf(
  r: typeof fantasyMoves.$inferSelect,
  now = new Date(),
): FantasyMove {
  return {
    id: r.id,
    kind: r.kind,
    add: r.add ?? null,
    drop: r.drop ?? null,
    bid: r.bid,
    landsOn: landedBy(r.landsOn ?? null, now),
    status: r.status,
    reason: r.reason,
    createdAt: r.createdAt,
    updatedAt: r.updatedAt,
  }
}

export async function movesEnabled(
  db: Database,
  viewerId: string,
): Promise<boolean> {
  const account = await db
    .select({ movesEnabled: espnAccounts.movesEnabled })
    .from(espnAccounts)
    .where(eq(espnAccounts.viewerId, viewerId))
    .get()
  return account?.movesEnabled ?? false
}

/** The move sheet's options for one of the Viewer's ESPN leagues. */
export async function moveOptions(
  env: Env,
  viewerId: string,
  row: LeagueRow,
): Promise<MoveOptions | null> {
  if (row.viewerId !== viewerId || row.provider !== 'espn') return null
  const db = dbFromD1(env.DB)
  const enabled = await movesEnabled(db, viewerId)
  const roster = (row.matchup?.mine.lineup ?? [])
    .map((p): RosterPlayer => ({
      espnId: p.espnId,
      name: p.name,
      positionId: p.positionId,
      proTeamId: p.proTeamId,
      headshot: p.headshot ?? null,
      playerId: p.playerId ?? null,
      teamId: p.teamId ?? null,
      teamAbbrev: p.teamAbbrev ?? null,
      teamLogo: p.teamLogo ?? null,
      slot: p.slot,
      starter: p.starter,
      injury: p.injury,
    }))
    .sort((a, b) => Number(b.starter) - Number(a.starter))
  let budget: MoveBudget | null = null
  let landsOn: LandsOn | null = null
  if (enabled && row.teamId !== null) {
    const session = await loadSession(env, viewerId)
    if (session) {
      const schedule = quickSchedule(row.sport, row.season)
      const league = await leagueRosters(
        session,
        row.sport,
        row.season,
        row.leagueId,
      ).catch(() => null)
      const teamId = league ? myTeamId(league, session.swid, row.teamId) : null
      budget = league && teamId !== null ? budgetOf(league, teamId) : null
      landsOn =
        league &&
        landing(row.sport, await schedule, league, movePeriods(league).lands)
    }
  }
  const s = await sealer(db, viewerId)
  const moves = s.opened(
    fantasyMoves,
    await db
      .select()
      .from(fantasyMoves)
      .where(s.is(fantasyMoves.leagueRowId, row.id))
      .orderBy(desc(fantasyMoves.createdAt))
      .limit(MOVES_SHOWN),
  )
  return {
    enabled,
    roster,
    budget,
    landsOn,
    moves: moves.map((m) => moveOf(m)),
  }
}

/** A move as the web's sheet and `/api/v1` send it (docs/adr/0010). */
export const moveInput = z
  .object({
    moveId: z.string().uuid(),
    kind: z.enum(['add', 'claim', 'drop']),
    add: z
      .object({ espnId: z.number().int(), name: z.string().min(1).max(120) })
      .nullable(),
    dropId: z.number().int().nullable(),
    bid: z.number().int().min(0).max(100_000).nullable(),
    /**
     * The `landsOn.period` the Viewer was shown: the move is refused if it
     * would land in another. Left out: not checked. Ignored for a claim.
     */
    landsOn: z.number().int().nullish(),
  })
  .meta({ id: 'RosterMoveInput' })

export interface MoveRequest {
  /** The page's id for the move, made when its sheet opened. */
  moveId: string
  kind: MoveKind
  /** Who to add or claim (the name as the Players tab showed it). */
  add: MovePlayer | null
  /** Who to drop: an ESPN id, named from the Viewer's roster. */
  dropId: number | null
  bid: number | null
  /** The scoring period the Viewer was told it lands in. */
  landsOn?: number | null
  /** The Mac app it came from, for the record (absent: the web). */
  device?: Device | null
}

/** A move id already used in another of the Viewer's leagues. */
const OTHER_LEAGUE = 'This moveId was used for a move in another league.'

/**
 * Make a move the Viewer confirmed: checked against the league's rosters
 * read now, recorded, then sent to ESPN once. A move already recorded
 * under its id in this league is returned as it stands, never sent again;
 * the id used in another league is refused (422).
 */
export async function sendMove(
  env: Env,
  viewerId: string,
  row: LeagueRow,
  request: MoveRequest,
  now = new Date(),
): Promise<FantasyMove> {
  if (row.viewerId !== viewerId || row.provider !== 'espn')
    throw new UserError('Moves work only in ESPN leagues.')
  const db = dbFromD1(env.DB)
  const s = await sealer(db, viewerId)
  const existing = s.maybe(
    fantasyMoves,
    await db
      .select()
      .from(fantasyMoves)
      .where(
        and(
          eq(fantasyMoves.id, request.moveId),
          eq(fantasyMoves.viewerId, viewerId),
        ),
      )
      .get(),
  )
  if (existing) {
    if (existing.leagueRowId !== row.id) throw new UserError(OTHER_LEAGUE, 422)
    return moveOf(existing)
  }
  if (!(await movesEnabled(db, viewerId)))
    throw new UserError('Turn on roster moves for ESPN on the Fantasy page.')
  const hourAgo = new Date(now.getTime() - 60 * 60_000).toISOString()
  const recent = s.opened(
    fantasyMoves,
    await db
      .select({
        viewerId: fantasyMoves.viewerId,
        leagueRowId: fantasyMoves.leagueRowId,
        status: fantasyMoves.status,
        updatedAt: fantasyMoves.updatedAt,
      })
      .from(fantasyMoves)
      .where(
        and(
          eq(fantasyMoves.viewerId, viewerId),
          gt(fantasyMoves.createdAt, hourAgo),
        ),
      ),
  )
  if (recent.length >= MOVES_PER_HOUR)
    throw new UserError(
      `That’s ${MOVES_PER_HOUR} moves this hour, the most Sportsline makes. Try again later, or make it on ESPN.`,
    )
  const stuck = now.getTime() - STUCK_MS
  if (
    recent.some(
      (m) =>
        m.leagueRowId === row.id &&
        m.status === 'sending' &&
        Date.parse(m.updatedAt) > stuck,
    )
  )
    throw new TryAgain('Another move in this league is still on its way.')
  const session = await loadSession(env, viewerId)
  if (!session) throw new UserError('Connect ESPN again to make moves.')
  const read = (scoringPeriod?: number) =>
    leagueRosters(
      session,
      row.sport,
      row.season,
      row.leagueId,
      scoringPeriod,
    ).catch(() => {
      throw new TryAgain(
        'Couldn’t read the league from ESPN. Nothing was sent.',
      )
    })
  // Only for the day it names: a move never waits for it.
  let schedule: WireProSchedule | null = null
  const scheduled = quickSchedule(row.sport, row.season).then((wire) => {
    schedule = wire
  })
  const league = await read()
  const { current, lands } = movePeriods(league)
  const landsOn = () =>
    request.kind === 'claim'
      ? null
      : landing(row.sport, schedule, league, lands)
  if (
    request.kind !== 'claim' &&
    request.landsOn != null &&
    request.landsOn !== lands
  ) {
    // Nothing is being sent, and the new day is the answer: worth a wait.
    await scheduled
    const next = landing(row.sport, schedule, league, lands)
    throw new LandingChanged(landingChangedText(row.sport, next), next)
  }
  const teamId = myTeamId(league, session.swid, row.teamId)
  if (teamId === null)
    throw new UserError('Couldn’t find your team in this league.')
  // Moves already made for tomorrow are only on tomorrow's rosters.
  const landed = lands === current ? league : await read(lands)
  const rosters = rosteredBy(landed)
  const named = new Map(
    (landed.teams ?? []).flatMap((t) =>
      (t.roster?.entries ?? []).flatMap((e) => {
        const p = e.playerPoolEntry?.player
        const id = p?.id ?? e.playerId
        return id === undefined ? [] : [[id, p?.fullName ?? `#${id}`] as const]
      }),
    ),
  )
  const drop =
    request.dropId === null
      ? null
      : {
          espnId: request.dropId,
          name: named.get(request.dropId) ?? `#${request.dropId}`,
        }
  const add = request.kind === 'drop' ? null : request.add
  const refused = checkMove({ kind: request.kind, add, drop, teamId, rosters })
  if (refused) throw new UserError(refused)
  const budget = request.kind === 'claim' ? budgetOf(league, teamId) : null
  const bid = budget ? Math.round(request.bid ?? 0) : null
  if (budget && bid !== null && (bid < budget.minimum || bid > budget.left))
    throw new UserError(
      `Bid between $${budget.minimum} and $${budget.left}, what’s left of your budget.`,
    )
  const stamp = now.toISOString()
  const recorded = await db
    .insert(fantasyMoves)
    .values(
      s.row(fantasyMoves, {
        id: request.moveId,
        viewerId,
        leagueRowId: row.id,
        kind: request.kind,
        add,
        drop,
        bid,
        landsOn: landsOn(),
        status: 'sending',
        reason: null,
        deviceTokenId: request.device?.tokenId ?? null,
        deviceName: request.device?.name ?? null,
        createdAt: stamp,
        updatedAt: stamp,
      }),
    )
    .onConflictDoNothing()
    .returning()
  // Recorded by a request alongside this one: that one sends it.
  if (recorded.length === 0) {
    const found = await db
      .select()
      .from(fantasyMoves)
      .where(eq(fantasyMoves.id, request.moveId))
      .get()
    // Only the Viewer's own can be opened.
    if (!found || found.viewerId !== viewerId)
      throw new UserError('That move couldn’t be made.')
    const other = s.open(fantasyMoves, found)
    if (other.leagueRowId !== row.id) throw new UserError(OTHER_LEAGUE, 422)
    return moveOf(other)
  }
  const sending = s.open(fantasyMoves, recorded[0])
  const reply = await postMove(session, row.sport, row.season, row.leagueId, {
    ...moveBody({
      kind: request.kind,
      teamId,
      memberId: bracedSwid(session.swid),
      scoringPeriod: current,
      add: add?.espnId ?? null,
      drop: drop?.espnId ?? null,
      bid,
    }),
  })
  const outcome = {
    ...readMoveReply(request.kind, reply.status, reply.body),
    // The schedule may have come while ESPN was answering.
    landsOn: landsOn(),
  }
  const updatedAt = new Date().toISOString()
  await db
    .update(fantasyMoves)
    .set(
      s.set(
        fantasyMoves,
        { id: request.moveId, viewerId },
        { ...outcome, updatedAt },
      ),
    )
    .where(eq(fantasyMoves.id, request.moveId))
  if (outcome.status === 'unknown' || (reply.status ?? 0) >= 500)
    await reportError(
      env,
      'espn',
      new Error(`ESPN move ${reply.status ?? 'no answer'}`),
      {
        viewerId,
        step: 'roster-move',
      },
    )
  return moveOf({ ...sending, ...outcome, updatedAt })
}
