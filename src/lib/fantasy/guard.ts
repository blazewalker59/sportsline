/**
 * Lineup guard (docs/adr/0018): the Viewer's own Starters who are out with
 * a Game still to come, who can take each one's place, and by when; and
 * which Alert that's worth, if any. Read from the league data a sync has
 * just read. It only ever looks: nothing here changes a Lineup. Pure.
 */

import { bestLineup, hasBegun, isOut } from './best'
import type { z } from 'zod'
import type { lineupGuardSchema } from '@/lib/api/schemas'
import type { FantasyLineup, LineupEntry, SlotMove } from './lineup'
import type { AlertMessage } from '@/lib/push/alerts'
import type { PushMessage } from '@/lib/push/apns'
import { shortNames } from '@/lib/liveCard/legs'
import { clockTime } from '@/lib/time/format'

export type LineupGuard = z.output<typeof lineupGuardSchema>

/** Someone is worth saying on screen this long before they lock. */
const SHOWN_FOR_MS = 24 * 3_600_000
/**
 * An Alert waits until this close to the lock: the news is likely final by
 * then, and there's still time to act on it.
 */
export const ALERT_FROM_MS = 2 * 3_600_000
/** Too late to act on. */
const TOO_LATE_MS = 60_000
/** What a sync said is believed for this long. */
export const FRESH_MS = 10 * 60_000
/** Alerts a league makes in a period, however often the news turns. */
export const ALERTS_A_PERIOD = 4

/** What a sync found, as kept. */
export interface GuardRead {
  /** When ESPN was asked. */
  asOf: string
  period: number
  /** Null: every Starter who can still be moved will play. */
  guard: LineupGuard | null
  /** Starters, and everyone on the roster who's out, by ESPN id. */
  starting: Array<number>
  out: Array<number>
}

/** What the Viewer was last told about a league. */
export interface GuardTold {
  period: number
  /** The Starters it said are out, and who it said can start. */
  out: Array<{ espnId: number; name: string }>
  in: Array<number>
  /** Starters it had no one for. */
  open: Array<number>
  /** Not to be corrected after this. */
  until: string
  sent: number
  at: string
  /** It's been taken back. */
  over: boolean
}

const moment = (at: string | null) => (at === null ? null : Date.parse(at))

/** Quick lineup is for head-to-head leagues (docs/design/iphone.md). */
export const isGuarded = (scoringType: string | undefined) =>
  scoringType?.startsWith('H2H') ?? false

/** Who takes each Starter's place, by a set of moves: arrivals by leavers. */
export function takers(
  lineup: FantasyLineup,
  moves: ReadonlyArray<SlotMove>,
): Map<number, LineupEntry> {
  const at = new Map(
    lineup.rows.flatMap((r) => (r.player ? [[r.player.espnId, r]] : [])),
  )
  const out = new Map<number, LineupEntry>()
  for (const slot of lineup.slots.filter((s) => s.kind === 'starter')) {
    const leaving = moves
      .flatMap((m) => at.get(m.espnId) ?? [])
      .filter((r) => r.slotId === slot.slotId)
      .map((r) => r.player!)
      // Whoever's out is replaced from the bench first.
      .sort((a, b) => Number(isOut(b.injury)) - Number(isOut(a.injury)))
    const coming = moves.filter((m) => m.toSlotId === slot.slotId)
    leaving.forEach((p, i) => {
      const by = coming.at(i)
      const row = by && i < coming.length ? at.get(by.espnId) : undefined
      if (row?.player) out.set(p.espnId, row.player)
    })
  }
  return out
}

/**
 * The guard for a Lineup read just now. `undefined` when it can't be told
 * (the schedule wasn't read), which is not the same as nothing wrong.
 */
export function lineupGuard(
  lineup: FantasyLineup,
  owned: ReadonlyMap<number, number>,
  now: number,
): LineupGuard | null | undefined {
  if (lineup.period.period !== lineup.periods.current.period) return null
  const moves = bestLineup(lineup, owned, now)
  if (moves === null) return undefined
  if (!lineup.editable) return null
  const entries = new Map(
    lineup.rows.flatMap((r) => (r.player ? [[r.player.espnId, r.player]] : [])),
  )
  const lockOf = (p: LineupEntry | undefined) => moment(p?.lock.at ?? null)
  const outs = lineup.rows.flatMap((r) => {
    const p = r.player
    if (r.kind !== 'starter' || !p || !isOut(p.injury)) return []
    const at = lockOf(p)
    return !p.lock.locked &&
      (p.games?.length ?? 0) > 0 &&
      !hasBegun(p, now) &&
      at !== null &&
      at > now
      ? [{ p, slot: r.slot, at }]
      : []
  })
  if (outs.length === 0) return null
  const takes = takers(lineup, moves)
  const bench = new Set(
    lineup.rows.flatMap((r) =>
      r.kind === 'bench' && r.player ? [r.player.espnId] : [],
    ),
  )
  /** Who comes off the bench at the end of the chain that starts here. */
  const comesIn = (espnId: number) => {
    let taker = takes.get(espnId)
    for (let n = 0; taker && !bench.has(taker.espnId) && n < 40; n++)
      taker = takes.get(taker.espnId)
    return taker
  }
  // Every move is one change: it's gone with the first of them to lock.
  const moved = moves.flatMap((m) => lockOf(entries.get(m.espnId)) ?? [])
  // By the day, an add counts only until the day's first Game.
  const adds = lineup.adds
  const until = moment(adds?.until ?? null)
  const canAdd = adds?.open === true && (until === null || until > now)
  const problems = outs.flatMap(({ p, slot, at }) => {
    const by = comesIn(p.espnId)
    if (!by && !canAdd) return []
    return [
      {
        espnId: p.espnId,
        name: p.name,
        slot,
        injury: p.injury!,
        locksAt: by
          ? Math.min(at, ...moved)
          : until === null
            ? at
            : Math.min(at, until),
        in: by ? { espnId: by.espnId, name: by.name } : null,
      },
    ]
  })
  // A set Lineup comes first: what's still open can wait for it.
  const fixed = problems.filter((x) => x.in)
  const first = fixed.length > 0 ? fixed : problems
  if (first.length === 0) return null
  const locksAt = Math.min(...first.map((x) => x.locksAt))
  if (locksAt <= now || locksAt - now > SHOWN_FOR_MS) return null
  return {
    period: lineup.period.period,
    locksAt: new Date(locksAt).toISOString(),
    out: problems
      .filter((x) => x.locksAt - now <= SHOWN_FOR_MS)
      .map((x) => ({ ...x, locksAt: new Date(x.locksAt).toISOString() })),
  }
}

/** What's still true of a guard as kept; null once it's old or locked. */
export function currentGuard(
  read: Pick<GuardRead, 'asOf' | 'guard'> | null | undefined,
  now: number,
): LineupGuard | null {
  const g = read?.guard
  if (!g || now - Date.parse(read.asOf) > FRESH_MS) return null
  return Date.parse(g.locksAt) > now ? g : null
}

// ─── The Alert ─────────────────────────────────────────────────────────────

export interface GuardAlert {
  message: (timeZone: string | null) => AlertMessage & PushMessage
  told: GuardTold
  /** Seconds until it's no use. */
  ttlSeconds: number
}

const and = (names: ReadonlyArray<string>) =>
  names.length < 2
    ? names.join('')
    : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`

/** "7:30 PM", where the device is; Eastern, and said to be, if unknown. */
const lockClock = (at: string, timeZone: string | null) =>
  timeZone ? clockTime(at, timeZone) : `${clockTime(at, 'America/New_York')} ET`

/**
 * What to say about a league now, if anything. One Alert for what's wrong,
 * and another only for news: someone else out, the Player it named out as
 * well, or a replacement where there was none. If the Starter is cleared or
 * already replaced, the Alert is quietly put right. After the lock, nothing.
 */
export function guardAlert(input: {
  leagueRowId: string
  /** Named when the Viewer has several leagues. */
  leagueName: string | null
  read: GuardRead
  told: GuardTold | null
  now: number
}): GuardAlert | null {
  const { leagueRowId, leagueName, read, now } = input
  const { guard, period } = read
  const told = input.told?.period === period ? input.told : null
  const base = {
    url: `/?scope=fantasy&matchup=${encodeURIComponent(leagueRowId)}&lineup=${period}`,
    tag: `lineup-${leagueRowId}`,
    final: false,
  }
  const open = told && !told.over ? told : null
  const left = (at: string) => Date.parse(at) - now
  const named = (id: number) => open?.out.some((t) => t.espnId === id) ?? false
  const at = new Date(now).toISOString()
  const sent = told?.sent ?? 0

  const until = guard ? left(guard.locksAt) : 0
  const news =
    guard !== null &&
    until <= ALERT_FROM_MS &&
    until > TOO_LATE_MS &&
    sent < ALERTS_A_PERIOD &&
    // Someone else is out; who it named is too; or there's someone now.
    (guard.out.some((p) => !named(p.espnId)) ||
      open?.in.some((id) => read.out.includes(id)) === true ||
      guard.out.some((p) => p.in && open?.open.includes(p.espnId)))
  // Someone it named plays after all, or isn't starting now.
  const back = (open?.out ?? []).filter(
    (p) => read.starting.includes(p.espnId) && !read.out.includes(p.espnId),
  )
  const gone = (open?.out ?? []).filter(
    (p) => !read.starting.includes(p.espnId),
  )
  if (!news && back.length + gone.length === 0) return null
  const out = (guard?.out ?? []).filter((p) => news || named(p.espnId))

  if (!guard || out.length === 0) {
    if (!open || left(open.until) <= TOO_LATE_MS) return null
    const who = back.length > 0 ? back : gone
    const names = and(shortNames(who.map((p) => p.name)))
    const title =
      back.length > 0
        ? `${names} ${who.length > 1 ? 'are' : 'is'} no longer out`
        : `${names} ${who.length > 1 ? 'aren’t' : 'isn’t'} starting`
    return {
      message: () => ({
        ...base,
        title: `FANTASY · ${title}`,
        body: leagueName ?? '',
        quiet: true,
      }),
      told: { ...open, at, over: true },
      ttlSeconds: Math.floor(left(open.until) / 1000),
    }
  }

  const locksAt = news
    ? guard.locksAt
    : out.map((p) => p.locksAt).reduce((a, b) => (b < a ? b : a))
  if (left(locksAt) <= TOO_LATE_MS) return null
  const comes = out.flatMap((p) => p.in ?? [])
  const names = shortNames([...out, ...comes].map((p) => p.name))
  const outs = names.slice(0, out.length)
  const ins = names.slice(out.length)
  const title =
    outs.length > 3
      ? `${outs.length} starters are out`
      : `${and(outs)} ${outs.length > 1 ? 'are' : 'is'} out`
  const can =
    ins.length === 0
      ? 'No one on your bench can start.'
      : `${ins.length > 3 ? `${ins.length} on your bench` : and(ins)} can start.`
  return {
    message: (timeZone) => ({
      ...base,
      title: `FANTASY · ${title}`,
      body: `${leagueName ? `${leagueName} · ` : ''}${can} Locks ${lockClock(locksAt, timeZone)}.`,
      ...(news ? {} : { quiet: true }),
    }),
    told: {
      period,
      out: out.map(({ espnId, name }) => ({ espnId, name })),
      in: comes.map((p) => p.espnId),
      open: out.filter((p) => !p.in).map((p) => p.espnId),
      until: locksAt,
      sent: news ? sent + 1 : sent,
      at,
      over: false,
    },
    ttlSeconds: Math.floor(left(locksAt) / 1000),
  }
}
