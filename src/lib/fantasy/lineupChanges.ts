/**
 * A Viewer's Lineup in an ESPN league (docs/adr/0010, "Lineups"): read
 * from ESPN each time, and changed only when they confirm it, sent once
 * with its outcome kept. A change with no answer settles when it, or the
 * Lineup it's in, is next read. Server only.
 */

import { and, eq, gt, inArray, lte } from 'drizzle-orm'
import { z } from 'zod'
import {
  EspnError,
  bracedSwid,
  leagueLineup,
  postMove,
  quickSchedule,
} from './client'
import { clearGuard, dropPostponed } from './guardRead'
import {
  CHANGES_PER_HOUR,
  landing,
  landingPeriod,
  lastPeriod,
  lineupBody,
  lineupRevision,
  lineupView,
  lockedIn,
  mixesIr,
  ownTeam,
  planLineup,
  settleLineup,
  slotsOf,
} from './lineup'
import {
  STUCK_MS,
  landingChangedText,
  movePeriods,
  readMoveReply,
} from './moves'
import { landedBy, movesEnabled } from './rosterMoves'
import { attachOurs, loadSession } from './sync'
import type { EspnSession } from './client'
import type { FantasyLineup, LineupChange, WireTeam } from './lineup'
import type { WireLeague } from './matchup'
import type { WireProSchedule } from './proSchedule'
import type { Device } from '@/lib/agents/tokens'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { Sealer } from '@/lib/sealed/sealer'
import type { fantasyLeagues } from '@/lib/db/schema'
import { dbFromD1 } from '@/lib/db'
import { lineupChanges } from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'
import { sealer } from '@/lib/sealed/keys'
import {
  LandingChanged,
  LineupConflict,
  TryAgain,
  UserError,
} from '@/lib/userError'

type LeagueRow = typeof fantasyLeagues.$inferSelect
type ChangeRow = typeof lineupChanges.$inferSelect
type Env = Pick<CloudflareEnv, 'DB' | 'ESPN_ENCRYPTION_KEY'>

const period = z.number().int().min(1).max(1000)

export const lineupInput = z
  .object({
    /** ESPN's scoring period: a day; in football, the week. Out: now's. */
    period: z
      .string()
      .regex(/^\d{1,4}$/)
      .transform(Number)
      .pipe(period)
      .optional(),
  })
  .meta({ id: 'LineupInput' })

export const lineupChangeInput = z
  .object({
    /** The app's id for the change: sent again, it's never made twice. */
    changeId: z.string().uuid(),
    /** The `period.period` and `revision` of the Lineup on screen. */
    period,
    revision: z.string().min(1).max(64),
    /** The `landsOn.period` the Viewer was shown: refused if it's changed. */
    landsOn: period,
    /** Only who changes slot, each once; made together or not at all. */
    moves: z
      .array(
        z.object({
          espnId: z.number().int(),
          toSlotId: z.number().int().min(0).max(99),
        }),
      )
      .min(1)
      .max(40)
      .refine((ms) => new Set(ms.map((m) => m.espnId)).size === ms.length, {
        message: 'Each player can be moved once in a change.',
      }),
  })
  .meta({ id: 'LineupChangeInput' })

export const lineupChangeIdInput = z.string().uuid()

const mine = (row: LeagueRow, viewerId: string) =>
  row.viewerId === viewerId && row.provider === 'espn'

const requestKey = (r: Pick<LineupRequest, 'period' | 'moves'>) =>
  [r.period, ...r.moves.map((m) => `${m.espnId}:${m.toSlotId}`).sort()].join(
    '|',
  )

function changeOf(r: ChangeRow, now = new Date()): LineupChange {
  return {
    id: r.id,
    leagueId: r.leagueRowId,
    period: r.period,
    landsOn: landedBy(r.landsOn, now) ?? r.landsOn,
    moves: r.moves,
    status: r.status,
    reason: r.reason,
    createdAt: r.createdAt,
    updatedAt: r.updatedAt,
  }
}

interface TeamRead {
  league: WireLeague
  team: WireTeam
}

/** The Viewer's own team, with its roster in a scoring period (or now). */
async function readTeam(
  session: EspnSession,
  row: LeagueRow,
  scoringPeriod?: number,
): Promise<TeamRead> {
  const read = (teamId: number | null) =>
    leagueLineup(
      session,
      row.sport,
      row.season,
      row.leagueId,
      teamId,
      scoringPeriod,
    ).catch((error: unknown) => {
      if (error instanceof EspnError && [401, 403].includes(error.status))
        throw new UserError('Connect ESPN again to see your lineup.')
      throw new TryAgain('Couldn’t read your lineup from ESPN.')
    })
  let league = await read(row.teamId)
  let team = ownTeam(league, session.swid)
  // The team kept for the league isn't the one they own: read theirs.
  if (team && team.id !== row.teamId && row.teamId !== null) {
    league = await read(team.id)
    team = ownTeam(league, session.swid)
  }
  if (!team) throw new UserError('Couldn’t find your team in this league.')
  if (!team.roster?.entries)
    throw new TryAgain('Couldn’t read your lineup from ESPN.')
  return { league, team }
}

async function sessionOf(env: Env, viewerId: string): Promise<EspnSession> {
  const session = await loadSession(env, viewerId)
  if (!session) throw new UserError('Connect ESPN again to see your lineup.')
  return session
}

/** Settle a change with no answer from the roster of the day it lands. */
async function settle(
  db: Database,
  s: Sealer,
  row: ChangeRow,
  team: WireTeam,
  now: Date,
): Promise<ChangeRow> {
  const settled = settleLineup(row, slotsOf(team), now)
  if (
    !settled ||
    (settled.status === row.status && settled.reason === row.reason)
  )
    return row
  const next = { ...settled, updatedAt: now.toISOString() }
  // Only while it's as read: an answer that just came in stands.
  const [kept] = await db
    .update(lineupChanges)
    .set(s.set(lineupChanges, { id: row.id, viewerId: row.viewerId }, next))
    .where(
      and(eq(lineupChanges.id, row.id), eq(lineupChanges.status, row.status)),
    )
    .returning()
  return s.maybe(lineupChanges, kept) ?? row
}

const findChange = async (
  db: Database,
  s: Sealer,
  viewerId: string,
  changeId: string,
): Promise<ChangeRow | undefined> =>
  s.maybe(
    lineupChanges,
    await db
      .select()
      .from(lineupChanges)
      .where(
        and(
          eq(lineupChanges.id, changeId),
          eq(lineupChanges.viewerId, viewerId),
        ),
      )
      .get(),
  )

/** The Viewer's Lineup in a scoring period; null unless it's ESPN's. */
export async function readLineup(
  env: Env,
  viewerId: string,
  row: LeagueRow,
  wanted?: number,
  now = new Date(),
): Promise<FantasyLineup | null> {
  if (!mine(row, viewerId)) return null
  const db = dbFromD1(env.DB)
  const session = await sessionOf(env, viewerId)
  const [{ league, team }, schedule, enabled] = await Promise.all([
    readTeam(session, row, wanted),
    quickSchedule(row.sport, row.season),
    movesEnabled(db, viewerId),
  ])
  const shown = wanted ?? movePeriods(league).current
  const view = await lineupView({
    sport: row.sport,
    season: row.season,
    league,
    team,
    period: shown,
    schedule,
    enabled,
  })
  if (shown > view.periods.last.period)
    throw new UserError('That’s after the season ends.')
  // Our Player and Team for each, as the last sync matched them; anyone
  // new since is matched now.
  const known = new Map(
    (row.matchup?.mine.lineup ?? []).map((p) => [p.espnId, p]),
  )
  const players = view.rows.flatMap((r) => r.player ?? [])
  const fresh = players.filter((p) => {
    const k = known.get(p.espnId)
    if (!k || k.playerId === undefined || k.proTeamId !== p.proTeamId)
      return true
    p.playerId = k.playerId
    p.teamId = k.teamId
    p.teamAbbrev = k.teamAbbrev
    p.teamLogo = k.teamLogo
    if (k.headshot !== undefined) p.headshot = k.headshot
    return false
  })
  if (fresh.length > 0) await attachOurs(db, row, fresh)
  await dropPostponed(db, row.sport, view)
  const s = await sealer(db, viewerId)
  const waiting = s.opened(
    lineupChanges,
    await db
      .select()
      .from(lineupChanges)
      .where(
        and(
          s.is(lineupChanges.leagueRowId, row.id),
          inArray(lineupChanges.status, ['sending', 'unknown']),
        ),
      ),
  )
  for (const change of waiting)
    if (change.landsOn.period === shown) await settle(db, s, change, team, now)
  return view
}

export type LineupRequest = z.output<typeof lineupChangeInput> & {
  /** The app it came from, for the record. */
  device?: Device | null
}

/**
 * Make a change the Viewer confirmed: checked against ESPN's roster read
 * now, recorded, then sent once. One already recorded under its id is
 * returned as it stands, never sent again.
 */
export async function changeLineup(
  env: Env,
  viewerId: string,
  row: LeagueRow,
  request: LineupRequest,
  now = new Date(),
): Promise<LineupChange> {
  if (!mine(row, viewerId)) throw new UserError('No such ESPN league', 404)
  const db = dbFromD1(env.DB)
  const same = (r: ChangeRow): LineupChange => {
    if (r.leagueRowId !== row.id || r.request !== requestKey(request))
      throw new UserError('This changeId was used for another change.', 422)
    return changeOf(r, now)
  }
  const s = await sealer(db, viewerId)
  const existing = await findChange(db, s, viewerId, request.changeId)
  if (existing) return same(existing)
  if (!(await movesEnabled(db, viewerId)))
    throw new UserError('Turn on roster moves for ESPN on the Fantasy page.')
  const recent = await db
    .select({ id: lineupChanges.id })
    .from(lineupChanges)
    .where(
      and(
        eq(lineupChanges.viewerId, viewerId),
        gt(
          lineupChanges.createdAt,
          new Date(now.getTime() - 60 * 60_000).toISOString(),
        ),
      ),
    )
  if (recent.length >= CHANGES_PER_HOUR)
    throw new UserError(
      `That’s ${CHANGES_PER_HOUR} lineup changes this hour. Try again later, or make it on ESPN.`,
    )
  // One still sending this long after lost its Worker: it's unknown.
  await db
    .update(lineupChanges)
    .set({ status: 'unknown', updatedAt: now.toISOString() })
    .where(
      and(
        s.is(lineupChanges.leagueRowId, row.id),
        eq(lineupChanges.status, 'sending'),
        lte(
          lineupChanges.createdAt,
          new Date(now.getTime() - STUCK_MS).toISOString(),
        ),
      ),
    )

  const { sport } = row
  const session = await sessionOf(env, viewerId)
  // Only for the dates it names: a change never waits for it.
  let schedule: WireProSchedule | null = null
  const scheduled = quickSchedule(sport, row.season).then((wire) => {
    schedule = wire
  })
  const shown = await readTeam(session, row, request.period)
  const { current, lands } = movePeriods(shown.league)
  if (request.period > lastPeriod(shown.league))
    throw new UserError('That’s after the season ends.')
  const moved = async (to: number) => {
    // Nothing is being sent, and the new day is the answer: worth a wait.
    await scheduled
    const landsOn = landing(sport, schedule, shown.league, to)
    return new LandingChanged(landingChangedText(sport, landsOn), landsOn)
  }
  // The day turned over since they were shown it.
  if (request.period < current)
    throw await moved(
      landingPeriod(sport, shown.league, shown.team, current, request.moves),
    )
  const locked = lockedIn(shown.team, request.moves)
  if (locked) throw new LineupConflict(`${locked} is locked.`, 'player_locked')
  if ((await lineupRevision(shown.team, request.period)) !== request.revision)
    throw new LineupConflict(
      'Your lineup changed on ESPN. Check it and try again.',
      'lineup_changed',
    )
  const to = landingPeriod(
    sport,
    shown.league,
    shown.team,
    request.period,
    request.moves,
  )
  if (to !== request.landsOn) throw await moved(to)
  // An IR move past the one day it can land on.
  if (
    request.period > lands &&
    landingPeriod(sport, shown.league, shown.team, 0, request.moves) !== 0
  )
    throw new UserError('Make IR moves from today’s lineup.')

  // One that lands later is checked against that day's roster.
  const landed =
    to === request.period ? shown : await readTeam(session, row, to)
  if (landed.team.id !== shown.team.id || landed.team.isTransactionLocked)
    throw new UserError('ESPN has locked your team.')
  const lockedThen = lockedIn(landed.team, request.moves)
  if (lockedThen)
    throw new LineupConflict(`${lockedThen} is locked.`, 'player_locked')
  const plan = planLineup(sport, landed.league, landed.team, request.moves)
  if ('refused' in plan) throw new UserError(plan.refused)
  // ESPN's records show no such change once IR moves land later: the day the
  // rest would land isn't known.
  if (lands > current && mixesIr(sport, plan.moves))
    throw new UserError('Make the IR move on its own.')

  const dates = () => ({
    period: {
      period: request.period,
      date: landing(sport, schedule, shown.league, request.period).date,
    },
    landsOn: landing(sport, schedule, shown.league, to),
  })
  const stamp = now.toISOString()
  // The league's one change on its way is its own unique row (schema.ts),
  // so of two at once only one is recorded, and only that one is sent.
  const [recorded] = await db
    .insert(lineupChanges)
    .values(
      s.row(lineupChanges, {
        id: request.changeId,
        viewerId,
        leagueRowId: row.id,
        ...dates(),
        moves: plan.moves,
        request: requestKey(request),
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
  if (!recorded) {
    const other = await findChange(db, s, viewerId, request.changeId)
    if (other) return same(other)
    throw new TryAgain('Another change in this league is still on its way.')
  }
  const sending = s.open(lineupChanges, recorded)
  const reply = await postMove(
    session,
    sport,
    row.season,
    row.leagueId,
    lineupBody({
      sport,
      teamId: landed.team.id,
      memberId: bracedSwid(session.swid),
      current,
      period: to,
      moves: plan.moves,
    }),
  )
  const read = readMoveReply('add', reply.status, reply.body)
  const outcome = {
    // The schedule may have come while ESPN was answering.
    ...dates(),
    status:
      read.status === 'done' || read.status === 'refused'
        ? read.status
        : ('unknown' as const),
    reason: read.reason,
    updatedAt: new Date().toISOString(),
  }
  await db
    .update(lineupChanges)
    .set(s.set(lineupChanges, { id: request.changeId, viewerId }, outcome))
    .where(eq(lineupChanges.id, request.changeId))
  if (outcome.status === 'done') await clearGuard(db, row.id)
  if (outcome.status === 'unknown')
    await reportError(
      env,
      'espn',
      new Error(`ESPN lineup ${reply.status ?? 'no answer'}`),
      { viewerId, step: 'lineup' },
    )
  return changeOf({ ...sending, ...outcome }, now)
}

/** A change as it stands, settled from ESPN's roster if it can be. */
export async function readLineupChange(
  env: Env,
  viewerId: string,
  row: LeagueRow,
  changeId: string,
  now = new Date(),
): Promise<LineupChange | null> {
  const db = dbFromD1(env.DB)
  const s = await sealer(db, viewerId)
  const change = await findChange(db, s, viewerId, changeId)
  if (!change || change.leagueRowId !== row.id) return null
  const age = now.getTime() - Date.parse(change.createdAt)
  // Settled for good, still being sent, or changed some other way since.
  if (
    !['sending', 'unknown'].includes(change.status) ||
    (change.status === 'sending' && age <= STUCK_MS) ||
    (change.status === 'unknown' && change.reason !== null)
  )
    return changeOf(change, now)
  const session = await loadSession(env, viewerId)
  const read =
    session &&
    (await readTeam(session, row, change.landsOn.period).catch(() => null))
  return changeOf(
    read ? await settle(db, s, change, read.team, now) : change,
    now,
  )
}

/** The change a request made, for a retry whose first run never answered. */
export async function sentLineupChange(
  env: Env,
  viewerId: string,
  changeId: string,
): Promise<LineupChange | undefined> {
  const db = dbFromD1(env.DB)
  const s = await sealer(db, viewerId)
  const change = await findChange(db, s, viewerId, changeId)
  return change && changeOf(change)
}
