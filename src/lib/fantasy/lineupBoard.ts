/**
 * The Roster screen's rules (docs/adr/0010, "Lineups"): what's picked up,
 * where it can go, the change that makes, and the day that lands. Every
 * lock, place and day is the server's, never worked out here. Pure.
 */

import type { FantasyLineup, LineupEntry } from './lineup'
import type { LandsOn } from './moves'
import { formatDay } from '@/lib/time/format'

export type LineupRow = FantasyLineup['rows'][number]
/** Who a change moves, and to which slot. */
export type Step = { espnId: number; toSlotId: number }
/** What's been tapped and waits for where: a Player, or an empty place. */
export type Pick = { man: number } | { empty: number }

/** The Roster screen as it's been left. */
export interface View {
  /** The scoring period shown; null: now's, by ESPN's own idea of it. */
  period: number | null
  pick: Pick | null
  /** A change for a later day, shown made, that waits for Move. */
  waits: Array<Step> | null
  /** It was sent, and would have landed on another day: this one. */
  moved: LandsOn | null
}

export const START: View = {
  period: null,
  pick: null,
  waits: null,
  moved: null,
}

export const putBack = (v: View): View => ({
  ...v,
  pick: null,
  waits: null,
  moved: null,
})

export const samePick = (a: Pick | null, b: Pick) =>
  a !== null &&
  ('man' in a
    ? 'man' in b && a.man === b.man
    : 'empty' in b && a.empty === b.empty)

export const pickOf = (r: LineupRow): Pick =>
  r.player ? { man: r.player.espnId } : { empty: r.slotId }

const rowOf = (b: FantasyLineup, man: number) =>
  b.rows.find((r) => r.player?.espnId === man)

export const manOf = (b: FantasyLineup, man: number): LineupEntry | null =>
  rowOf(b, man)?.player ?? null

const wayTo = (m: LineupEntry | null, slotId: number) =>
  m && !m.lock.locked ? m.moves.find((w) => w.slotId === slotId) : undefined

export function canPick(b: FantasyLineup, pick: Pick): boolean {
  if (!b.editable) return false
  if ('empty' in pick) return true
  const m = manOf(b, pick.man)
  return m !== null && !m.lock.locked
}

/** The change that puts what's picked up here, if ESPN would take it. */
export function changeTo(
  b: FantasyLineup,
  pick: Pick,
  here: Pick,
): Array<Step> | null {
  if (!b.editable || ('empty' in pick && 'empty' in here)) return null
  const man = 'man' in pick ? pick.man : (here as { man: number }).man
  const other = 'man' in pick && 'man' in here ? here.man : null
  const from = rowOf(b, man)?.slotId
  const to =
    other !== null
      ? rowOf(b, other)?.slotId
      : 'empty' in pick
        ? pick.empty
        : (here as { empty: number }).empty
  if (from === undefined || to === undefined || from === to) return null
  if (!wayTo(manOf(b, man), to)) return null
  if (other === null) return [{ espnId: man, toSlotId: to }]
  if (!wayTo(manOf(b, other), from)) return null
  return [
    { espnId: man, toSlotId: to },
    { espnId: other, toSlotId: from },
  ]
}

/** When a change lands: the latest of its moves. */
export function landsOf(
  b: FantasyLineup,
  change: ReadonlyArray<Step>,
): LandsOn | null {
  let out: LandsOn | null = null
  for (const s of change) {
    const on = wayTo(manOf(b, s.espnId), s.toSlotId)?.landsOn
    if (on && (!out || on.period > out.period)) out = on
  }
  return out
}

/** The change still means here what it meant where it was made. */
export function takes(b: FantasyLineup, change: ReadonlyArray<Step>): boolean {
  if (!b.editable) return false
  const at = (s: Step) => rowOf(b, s.espnId)?.slotId
  if (
    !change.every(
      (s) => at(s) !== s.toSlotId && wayTo(manOf(b, s.espnId), s.toSlotId),
    )
  )
    return false
  const [one, two] = change
  if (change.length === 2)
    return at(one) === two.toSlotId && at(two) === one.toSlotId
  return (
    b.slots.some((s) => s.slotId === one.toSlotId && s.kind === 'bench') ||
    b.rows.some((r) => r.slotId === one.toSlotId && !r.player)
  )
}

/** The Lineup with a change made; one read since may have it already. */
export function withChange(
  b: FantasyLineup,
  change: ReadonlyArray<Step>,
): FantasyLineup {
  if (
    change.every(
      (s) => (rowOf(b, s.espnId)?.slotId ?? s.toSlotId) === s.toSlotId,
    )
  )
    return b
  const rows = b.rows.map((r) => ({ ...r }))
  const at = (man: number) => rows.findIndex((r) => r.player?.espnId === man)
  const [one, two] = change
  const i = at(one.espnId)
  if (i < 0) return b
  if (change.length === 2) {
    const j = at(two.espnId)
    if (j < 0) return b
    ;[rows[i].player, rows[j].player] = [rows[j].player, rows[i].player]
    return { ...b, rows }
  }
  const who = rows[i].player
  rows[i].player = null
  const free = rows.find((r) => r.slotId === one.toSlotId && !r.player)
  if (free) free.player = who
  else {
    const slot = b.slots.find((s) => s.slotId === one.toSlotId)
    if (!slot) return b
    const last = rows.map((r) => r.slotId).lastIndexOf(slot.slotId)
    rows.splice(last < 0 ? rows.length : last + 1, 0, {
      slotId: slot.slotId,
      slot: slot.slot,
      kind: slot.kind,
      player: who,
    })
  }
  // The bench closes up: its empty places aren't listed.
  return { ...b, rows: rows.filter((r) => r.kind !== 'bench' || r.player) }
}

/** Room for one more on the bench, a place to go while someone's picked up. */
export function openBench(b: FantasyLineup): LineupRow | null {
  const s = b.slots.find((x) => x.kind === 'bench')
  if (!s) return null
  const there = b.rows.filter((r) => r.kind === 'bench' && r.player).length
  return there < s.count
    ? { slotId: s.slotId, slot: s.slot, kind: 'bench', player: null }
    : null
}

/**
 * The screen once a Lineup's been read: anyone ESPN has locked since is put
 * back, and what can only land on another day is taken to that day.
 */
export function reconcile(v: View, b: FantasyLineup): View {
  const shown = b.period.period
  if (v.period !== null && v.period !== shown) return v
  if (v.waits) {
    const man = v.waits[0].espnId
    if (!takes(b, v.waits))
      return canPick(b, { man }) ? { ...putBack(v), pick: { man } } : putBack(v)
    const on = landsOf(b, v.waits)
    return on && on.period !== shown ? { ...v, period: on.period } : v
  }
  if (!v.pick) return v
  if (!canPick(b, v.pick)) return putBack(v)
  if ('empty' in v.pick) return v
  const ways = manOf(b, v.pick.man)?.moves ?? []
  if (ways.length === 0) return v
  const soonest = Math.min(...ways.map((w) => w.landsOn.period))
  return soonest === shown ? v : { ...v, period: soonest }
}

/**
 * A tap on a place: pick up, put back or put down. Only a change that lands
 * now is to be sent by it (`send`); any other waits for Move.
 */
export function tap(
  v: View,
  b: FantasyLineup,
  here: Pick,
  busy: boolean,
): { view: View; send?: Array<Step> } {
  if (v.waits || samePick(v.pick, here)) return { view: putBack(v) }
  // One change at a time: nothing's picked up until the last is settled.
  if (busy) return { view: v }
  const change = v.pick && changeTo(b, v.pick, here)
  const on = change && landsOf(b, change)
  if (change && on)
    return on.isNow && on.period === b.period.period
      ? { view: putBack(v), send: change }
      : {
          view: {
            period: on.period === b.period.period ? v.period : on.period,
            pick: null,
            waits: change,
            moved: null,
          },
        }
  if (!canPick(b, here)) return { view: v }
  return { view: reconcile({ ...putBack(v), pick: here }, b) }
}

type Periods = FantasyLineup['periods']

/** "Saturday, December 26", "Week 17"; by its place when the date's unknown. */
export function periodName(
  p: Periods,
  at: { period: number; date: string | null },
): string {
  if (at.date)
    return formatDay(at.date, {
      weekday: 'long',
      month: 'long',
      day: 'numeric',
    })
  if (p.unit === 'week') return `Week ${at.period}`
  const ahead = at.period - p.current.period
  return ahead === 0 ? 'Today' : ahead === 1 ? 'Tomorrow' : 'Later'
}

/** "Takes effect Saturday, December 26": said before a change is sent. */
export function effectText(p: Periods, on: LandsOn, again = false): string {
  const day = on.isNow
    ? 'today'
    : on.date || p.unit === 'week'
      ? periodName(p, on)
      : periodName(p, on).toLowerCase()
  return `${again ? 'This now takes' : 'Takes'} effect ${day}`
}

/** They have no Game in this period; false when that isn't known. */
export const isOff = (m: LineupEntry) => m.games?.length === 0

/** Why a Starter won't score, if they won't. */
export function problemOf(m: LineupEntry, weekly: boolean): string | null {
  if (m.injury === 'SUSPENSION') return 'Suspended'
  if (m.injury === 'OUT' || m.injury === 'INJURY_RESERVE') return 'Out'
  return isOff(m) ? (weekly ? 'Bye week' : 'No game') : null
}

export interface Figures {
  points: number
  projected: number | null
  /** Starters who'll score, of how many; null when it isn't known. */
  playing: { of: number; count: number } | null
  /** Starting places that need someone, and can still be changed. */
  toFix: number
}

export function figuresOf(b: FantasyLineup): Figures {
  const weekly = b.periods.unit === 'week'
  const starters = b.rows.filter((r) => r.kind === 'starter')
  const men = starters.flatMap((r) => r.player ?? [])
  const projected = men.flatMap((m) => m.projected ?? [])
  const sum = (ns: Array<number>) => ns.reduce((a, n) => a + n, 0)
  return {
    points: sum(men.map((m) => m.points ?? 0)),
    projected: projected.length > 0 ? sum(projected) : null,
    playing: men.every((m) => m.games !== null)
      ? {
          of: starters.length,
          count: men.filter((m) => !problemOf(m, weekly)).length,
        }
      : null,
    toFix: starters.filter(
      ({ player: m }) =>
        !m || (!m.lock.locked && problemOf(m, weekly) !== null),
    ).length,
  }
}

const NEAR_MS = 10 * 60_000

/**
 * How soon to read a Lineup on screen again: often only near a lock, and
 * not at all once nothing in it can lock. The times say how often to look;
 * only ESPN's word locks anyone.
 */
export function readAgainIn(b: FantasyLineup, now: number): number | false {
  const open = b.rows.flatMap((r) =>
    r.player && !r.player.lock.locked ? [r.player] : [],
  )
  if (b.period.period !== b.periods.current.period || open.length === 0)
    return false
  const near = open.some(
    (m) => m.lock.at && Math.abs(Date.parse(m.lock.at) - now) <= NEAR_MS,
  )
  return near ? 15_000 : 60_000
}
