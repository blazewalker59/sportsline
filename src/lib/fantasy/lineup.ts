/**
 * Setting a Lineup in an ESPN league (docs/adr/0010, "Lineups"): the
 * Viewer's own team in one scoring period with every place each Player can
 * go, the check made just before sending a change, what's sent, and how a
 * change with no answer settles from the roster later. Locks are ESPN's
 * own word (`lineupLocked`), never the clock's. Pure.
 */

import { isCategoryScoring, leagueCategories } from './categories'
import { lineupOf, round } from './matchup'
import { STUCK_MS, movePeriods } from './moves'
import { periodDay } from './proSchedule'
import { SPORTS, slotName } from './sports'
import type { z } from 'zod'
import type {
  fantasyLineupSchema,
  lineupChangeSchema,
  lineupEntrySchema,
  lineupSlotSchema,
} from '@/lib/api/schemas'
import type { WireEntry, WireLeague } from './matchup'
import type { LandsOn } from './moves'
import type { WireProSchedule } from './proSchedule'
import type { FantasySport } from './sports'

export type FantasyLineup = z.output<typeof fantasyLineupSchema>
export type LineupEntry = z.output<typeof lineupEntrySchema>
export type LineupSlot = z.output<typeof lineupSlotSchema>
export type LineupChange = z.output<typeof lineupChangeSchema>
export type LineupChangeMove = LineupChange['moves'][number]
type SlotKind = LineupSlot['kind']

/** A Viewer's lineup changes in an hour, at most. */
export const CHANGES_PER_HOUR = 60

const BENCH: Record<FantasySport, number> = {
  football: 20,
  basketball: 12,
  baseball: 16,
}

export function slotKind(sport: FantasySport, slotId: number): SlotKind {
  if (slotId === BENCH[sport]) return 'bench'
  return SPORTS[sport].notStarting.has(slotId) ? 'ir' : 'starter'
}

export type WireTeam = NonNullable<WireLeague['teams']>[number]

/**
 * The team the Viewer owns by ESPN's own word, and no other: a league
 * manager's session could change anyone's, so there's no falling back.
 */
export function ownTeam(league: WireLeague, swid: string): WireTeam | null {
  const want = `{${swid.trim().replace(/[{}]/g, '').toUpperCase()}}`
  return (
    league.teams?.find(
      (t) =>
        t.owners?.some((o) => o.toUpperCase() === want) ||
        t.primaryOwner?.toUpperCase() === want,
    ) ?? null
  )
}

const idOf = (e: WireEntry) => e.playerPoolEntry?.player?.id ?? e.playerId
const nameOf = (e: WireEntry) =>
  e.playerPoolEntry?.player?.fullName ?? `#${idOf(e)}`
const lockedNow = (e: WireEntry) => e.playerPoolEntry?.lineupLocked === true

/** Who is in which slot. */
export function slotsOf(team: WireTeam): Map<number, number> {
  const out = new Map<number, number>()
  for (const e of team.roster?.entries ?? []) {
    const id = idOf(e)
    if (id !== undefined && e.lineupSlotId !== undefined)
      out.set(id, e.lineupSlotId)
  }
  return out
}

/** Stands for who is in which slot in a period: any change makes another. */
export async function lineupRevision(
  team: WireTeam,
  period: number,
): Promise<string> {
  const places = [...slotsOf(team)]
    .sort(([a], [b]) => a - b)
    .map(([id, slot]) => `${id}:${slot}`)
  const hash = await crypto.subtle.digest(
    'SHA-256',
    new TextEncoder().encode([period, team.id, ...places].join('|')),
  )
  return Array.from(new Uint8Array(hash).slice(0, 12), (b) =>
    b.toString(16).padStart(2, '0'),
  ).join('')
}

/** The league's places in reading order: starters, bench, IR. */
function placesOf(
  sport: FantasySport,
  league: WireLeague,
  team: WireTeam,
): Array<LineupSlot> {
  const counts = league.settings?.rosterSettings?.lineupSlotCounts ?? {}
  const order = SPORTS[sport].slotOrder
  const rank = (id: number) => {
    const kind = slotKind(sport, id)
    if (kind !== 'starter') return (kind === 'bench' ? 1000 : 2000) + id
    const at = order.indexOf(id)
    return at < 0 ? 500 + id : at
  }
  const ids = new Set([
    ...Object.keys(counts)
      .map(Number)
      .filter((id) => (counts[id] ?? 0) > 0),
    ...slotsOf(team).values(),
  ])
  return [...ids]
    .sort((a, b) => rank(a) - rank(b))
    .map((slotId) => ({
      slotId,
      slot: slotName(sport, slotId),
      kind: slotKind(sport, slotId),
      count: counts[slotId] ?? 0,
    }))
}

/** Where a Player can go in this league, not counting where they are. */
function openTo(
  sport: FantasySport,
  league: WireLeague,
  e: WireEntry,
): Array<number> {
  const counts = league.settings?.rosterSettings?.lineupSlotCounts ?? {}
  const p = e.playerPoolEntry?.player
  return [...new Set([...(p?.eligibleSlots ?? []), BENCH[sport]])].filter(
    (slot) =>
      slot !== e.lineupSlotId &&
      ((counts[slot] ?? 0) > 0 ||
        (slot === BENCH[sport] &&
          league.settings?.rosterSettings?.isBenchUnlimited === true)) &&
      (slotKind(sport, slot) !== 'ir' || p?.injured === true),
  )
}

/** Moves to or from IR land with adds and drops; the rest on their day. */
const throughIr = (sport: FantasySport, from: number, to: number) =>
  slotKind(sport, from) === 'ir' || slotKind(sport, to) === 'ir'

/** A period and its day (null in football, or if it isn't known). */
const datedBy =
  (sport: FantasySport, schedule: WireProSchedule | null) =>
  (period: number) => ({
    period,
    date:
      sport === 'football' || !schedule ? null : periodDay(schedule, period),
  })

export function landing(
  sport: FantasySport,
  schedule: WireProSchedule | null,
  league: WireLeague,
  period: number,
): LandsOn {
  return {
    ...datedBy(sport, schedule)(period),
    isNow: period === movePeriods(league).current,
  }
}

export const lastPeriod = (league: WireLeague) =>
  Math.max(movePeriods(league).current, league.status?.finalScoringPeriod ?? 0)

/** Why a period's Lineup can't be changed; null when it can. */
function readOnly(
  league: WireLeague,
  team: WireTeam,
  period: number,
  enabled: boolean,
): FantasyLineup['readOnlyReason'] {
  const { current } = movePeriods(league)
  const final = league.status?.finalScoringPeriod
  if (final !== undefined && current > final) return 'season_over'
  if (period < current) return 'period_over'
  if (team.isTransactionLocked) return 'team_locked'
  return enabled ? null : 'moves_off'
}

/** Each pro team's Games in a scoring period, by ESPN's team id, soonest first. */
export function gamesByTeam(schedule: WireProSchedule | null, period: number) {
  const pros = schedule?.settings?.proTeams ?? []
  const abbrevs = new Map(pros.map((t) => [t.id, t.abbrev]))
  return new Map(
    pros.map((t) => [
      t.id,
      (t.proGamesByScoringPeriod?.[period] ?? [])
        .flatMap((g) => {
          if (g.date === undefined) return []
          const home = g.homeProTeamId === t.id
          const other = home ? g.awayProTeamId : g.homeProTeamId
          return [
            {
              startsAt: g.date,
              opponent: abbrevs.get(other) ?? null,
              home,
              tbd: g.startTimeTBD === true,
            },
          ]
        })
        .sort((a, b) => a.startsAt - b.startsAt),
    ]),
  )
}

/** The Viewer's team in one scoring period, as the lineup screen shows it. */
export async function lineupView(input: {
  sport: FantasySport
  season: number
  league: WireLeague
  team: WireTeam
  period: number
  /** Null when it couldn't be read: no dates or Games. */
  schedule: WireProSchedule | null
  /** The Viewer turned roster moves on for ESPN. */
  enabled: boolean
}): Promise<FantasyLineup> {
  const { sport, league, team, period, schedule } = input
  const { current, lands } = movePeriods(league)
  const dated = datedBy(sport, schedule)
  const readOnlyReason = readOnly(league, team, period, input.enabled)
  const byGame =
    (league.settings?.rosterSettings?.lineupLocktimeType ??
      'INDIVIDUAL_GAME') === 'INDIVIDUAL_GAME'
  const scoring = league.settings?.scoringSettings
  const categories = isCategoryScoring(scoring?.scoringType)
    ? leagueCategories(sport, scoring?.scoringItems ?? [])
    : null

  const gamesOf = gamesByTeam(schedule, period)
  const starts = [...gamesOf.values()]
    .flat()
    .filter((g) => !g.tbd)
    .map((g) => g.startsAt)
  const first = starts.length > 0 ? Math.min(...starts) : null

  const entries = team.roster?.entries ?? []
  const players = new Map(
    lineupOf(sport, entries, period, categories).map((p) => [p.espnId, p]),
  )
  const entryOf = (e: WireEntry): LineupEntry | null => {
    const id = idOf(e)
    const p = id === undefined ? undefined : players.get(id)
    if (!p) return null
    const { breakdown: _b, dayStats: _d, owned: _o, ...shown } = p
    const over = period < current
    const locked = over || lockedNow(e)
    const games = schedule
      ? (p.proTeamId !== null && gamesOf.get(p.proTeamId)) || []
      : null
    const at = byGame ? games?.find((g) => !g.tbd)?.startsAt : first
    const season = e.playerPoolEntry?.player?.stats?.find(
      (s) => s.id === `00${input.season}`,
    )
    return {
      ...shown,
      points: categories ? null : p.points,
      projected: categories ? null : p.projected,
      average:
        categories || season?.appliedAverage === undefined
          ? null
          : round(season.appliedAverage),
      lock: {
        locked,
        reason: !locked
          ? null
          : over
            ? 'period_over'
            : byGame
              ? 'game_started'
              : 'first_game',
        at: at == null ? null : new Date(at).toISOString(),
      },
      moves:
        locked || readOnlyReason
          ? []
          : openTo(sport, league, e).flatMap((slotId) => {
              const ir = throughIr(sport, p.slotId, slotId)
              // IR moves only land on one day: not offered after it.
              if (ir && period > lands) return []
              if (
                ir &&
                lands > current &&
                !roomFor(sport, league, team, slotId)
              )
                return []
              return [
                {
                  slotId,
                  landsOn: landing(
                    sport,
                    schedule,
                    league,
                    ir ? lands : period,
                  ),
                },
              ]
            }),
      games,
    }
  }

  const slots = placesOf(sport, league, team)
  return {
    period: dated(period),
    periods: {
      unit: sport === 'football' ? 'week' : 'day',
      current: dated(current),
      last: dated(lastPeriod(league)),
    },
    revision: await lineupRevision(team, period),
    editable: readOnlyReason === null,
    readOnlyReason,
    slots,
    rows: slots.flatMap((s) => {
      const here: Array<LineupEntry | null> = entries
        .filter((e) => e.lineupSlotId === s.slotId)
        .flatMap((e) => entryOf(e) ?? [])
      while (here.length < s.count) here.push(null)
      return here.map((player) => ({
        slotId: s.slotId,
        slot: s.slot,
        kind: s.kind,
        player,
      }))
    }),
    adds: {
      open: period === lands,
      until:
        sport === 'football' || first === null
          ? null
          : new Date(first).toISOString(),
    },
  }
}

/** What a change asks: who goes where. */
export interface SlotMove {
  espnId: number
  toSlotId: number
}

/**
 * The scoring period a change lands in: its own, unless anyone in it goes
 * to or from IR, which lands when an add or drop would.
 */
export function landingPeriod(
  sport: FantasySport,
  league: WireLeague,
  team: WireTeam,
  period: number,
  moves: ReadonlyArray<SlotMove>,
): number {
  const slots = slotsOf(team)
  return moves.some((m) =>
    throughIr(sport, slots.get(m.espnId) ?? BENCH[sport], m.toSlotId),
  )
    ? Math.max(period, movePeriods(league).lands)
    : period
}

/**
 * Whether someone can come off IR into a starting place once IR moves land
 * later than today: only an empty one, or in a swap with someone who can go
 * on IR. Benching whoever's there would be a move of another kind
 * (mixesIr). The bench and IR are always worth asking for: a drop may make
 * room by the day it lands.
 */
function roomFor(
  sport: FantasySport,
  league: WireLeague,
  team: WireTeam,
  slotId: number,
): boolean {
  if (slotId === BENCH[sport] || slotKind(sport, slotId) === 'ir') return true
  const there = (team.roster?.entries ?? []).filter(
    (e) => e.lineupSlotId === slotId,
  )
  return (
    there.length <
      (league.settings?.rosterSettings?.lineupSlotCounts?.[slotId] ?? 0) ||
    there.some((e) =>
      openTo(sport, league, e).some((to) => slotKind(sport, to) === 'ir'),
    )
  )
}

/** Whether a change has both moves to or from IR and moves that aren't. */
export const mixesIr = (
  sport: FantasySport,
  moves: ReadonlyArray<LineupChangeMove>,
) =>
  new Set(moves.map((m) => throughIr(sport, m.fromSlotId, m.toSlotId))).size > 1

/** Who in a change ESPN has locked, by name. */
export function lockedIn(
  team: WireTeam,
  moves: ReadonlyArray<SlotMove>,
): string | null {
  const ids = new Set(moves.map((m) => m.espnId))
  const e = team.roster?.entries?.find(
    (x) => ids.has(idOf(x) ?? NaN) && lockedNow(x),
  )
  return e ? nameOf(e) : null
}

/**
 * A change against the roster of the day it lands: the slot moves to send
 * (whoever is there already left out), or why it can't go. Every rule is
 * checked on the result, so a swap or a chain is one change.
 */
export function planLineup(
  sport: FantasySport,
  league: WireLeague,
  team: WireTeam,
  moves: ReadonlyArray<SlotMove>,
): { moves: Array<LineupChangeMove> } | { refused: string } {
  const settings = league.settings?.rosterSettings
  const counts = settings?.lineupSlotCounts ?? {}
  const entries = new Map(
    (team.roster?.entries ?? []).map((e) => [idOf(e), e] as const),
  )
  const before = slotsOf(team)
  const after = new Map(before)
  const plan: Array<LineupChangeMove> = []
  for (const m of moves) {
    const e = entries.get(m.espnId)
    const from = before.get(m.espnId)
    if (!e || from === undefined)
      return { refused: 'Someone in this change isn’t on your team that day.' }
    if (from === m.toSlotId) continue
    if (!openTo(sport, league, e).includes(m.toSlotId))
      return {
        refused: `${nameOf(e)} can’t go to ${slotName(sport, m.toSlotId)}.`,
      }
    after.set(m.espnId, m.toSlotId)
    plan.push({
      espnId: m.espnId,
      name: nameOf(e),
      fromSlotId: from,
      from: slotName(sport, from),
      toSlotId: m.toSlotId,
      to: slotName(sport, m.toSlotId),
    })
  }
  if (plan.length === 0) return { refused: 'Your lineup is already set so.' }
  const inSlot = (at: Map<number, number>, slot: number) =>
    [...at.values()].filter((s) => s === slot).length
  for (const slot of new Set(plan.map((m) => m.toSlotId))) {
    if (slot === BENCH[sport] && settings?.isBenchUnlimited) continue
    const count = inSlot(after, slot)
    if (count > (counts[slot] ?? 0) && count > inSlot(before, slot))
      return { refused: `No room at ${slotName(sport, slot)}.` }
  }
  // Off IR takes a roster place, wherever they go.
  const active = (at: Map<number, number>) =>
    [...at.values()].filter((s) => slotKind(sport, s) !== 'ir').length
  const room = Object.entries(counts)
    .filter(([slot]) => slotKind(sport, Number(slot)) !== 'ir')
    .reduce((sum, [, n]) => sum + n, 0)
  if (active(after) > room && active(after) > active(before))
    return { refused: 'Your roster is full. Drop someone first.' }
  return { moves: plan }
}

/**
 * What ESPN takes for a lineup change, as its own site sends it: `ROSTER`
 * for the current scoring period, `FUTURE_ROSTER` for a later one. A move to
 * or from IR is always `ROSTER` for the current one, like a drop: ESPN lands
 * it itself (`transactionScoringPeriod`), and refuses it as a future one
 * ("BE moves not allowed for future lineup transactions.").
 */
export interface WireLineupChange {
  isLeagueManager: false
  teamId: number
  type: 'ROSTER' | 'FUTURE_ROSTER'
  memberId: string
  scoringPeriodId: number
  executionType: 'EXECUTE'
  items: Array<{
    playerId: number
    type: 'LINEUP'
    fromLineupSlotId: number
    toLineupSlotId: number
  }>
}

export function lineupBody(input: {
  sport: FantasySport
  teamId: number
  /** The Viewer's SWID, braced (their ESPN member id). */
  memberId: string
  current: number
  /** The scoring period it lands in. */
  period: number
  moves: ReadonlyArray<LineupChangeMove>
}): WireLineupChange {
  const later =
    input.period > input.current &&
    !input.moves.some((m) => throughIr(input.sport, m.fromSlotId, m.toSlotId))
  return {
    isLeagueManager: false,
    teamId: input.teamId,
    type: later ? 'FUTURE_ROSTER' : 'ROSTER',
    memberId: input.memberId,
    scoringPeriodId: later ? input.period : input.current,
    executionType: 'EXECUTE',
    items: input.moves.map((m) => ({
      playerId: m.espnId,
      type: 'LINEUP',
      fromLineupSlotId: m.fromSlotId,
      toLineupSlotId: m.toSlotId,
    })),
  }
}

/**
 * How a change with no answer came out, from the roster of the day it
 * lands: ESPN makes all of it or none. Null while it's too soon to say.
 */
export function settleLineup(
  change: Pick<LineupChange, 'moves' | 'status' | 'createdAt'>,
  slots: ReadonlyMap<number, number>,
  now: Date,
): Pick<LineupChange, 'status' | 'reason'> | null {
  const late = now.getTime() - Date.parse(change.createdAt) > STUCK_MS
  if (change.status !== 'unknown' && !(change.status === 'sending' && late))
    return null
  if (change.moves.every((m) => slots.get(m.espnId) === m.toSlotId))
    return { status: 'done', reason: null }
  if (!late) return null
  if (change.moves.every((m) => slots.get(m.espnId) === m.fromSlotId))
    return { status: 'refused', reason: 'ESPN has no record of it.' }
  return {
    status: 'unknown',
    reason: 'Your lineup has changed since. Check it on ESPN.',
  }
}
