/**
 * What Quick lineup shows for the Lineup as it is now: who moves where and
 * for whom, who's out with no one to replace them, and by when. The choice
 * is best.ts's, the times Lineup guard's (docs/adr/0018). Pure.
 */

import { bestLineup, hasBegun, isOut } from './best'
import { lineupGuard, takers } from './guard'
import type { LineupGuard } from './guard'
import type { FantasyLineup, LineupEntry, SlotMove } from './lineup'

export interface QuickLine {
  player: LineupEntry
  /** "BN", "SG". */
  from: string
  to: string
  /** Off the bench, into the Lineup. */
  comesIn: boolean
  /** Whose place they take. */
  takes: LineupEntry | null
}

export interface QuickPlan {
  /** Null when the schedule couldn't be read. */
  moves: Array<SlotMove> | null
  lines: Array<QuickLine>
  /** Out, still starting, and no one on the bench can. */
  open: Array<{ player: LineupEntry; slotId: number; slot: string }>
  /** Why each of the bench can't, when one Starter is all that's wrong. */
  bench: Array<{ player: LineupEntry; why: string }>
  /** When it's too late, if someone's out. */
  locksAt: string | null
  /** The period the moves land in, as it must be sent. */
  landsOn: number
  playing: { was: number; will: number }
}

const shortSlot = (slot: string) => (slot === 'Bench' ? 'BN' : slot)

/** "a C", "an SG". */
export const aSlot = (slot: string) =>
  `${/^[AEFHILMNORSX]/.test(slot) && !/^(?:FLEX|LF)/.test(slot) ? 'an' : 'a'} ${slot}`

export function quickPlan(
  lineup: FantasyLineup,
  owned: ReadonlyMap<number, number>,
  now: number,
): QuickPlan {
  const moves = bestLineup(lineup, owned, now)
  const at = new Map(
    lineup.rows.flatMap((r) => (r.player ? [[r.player.espnId, r]] : [])),
  )
  const slots = new Map(lineup.slots.map((s) => [s.slotId, s]))
  const guard: LineupGuard | null = lineupGuard(lineup, owned, now) ?? null
  const leaves = new Map(
    [...takers(lineup, moves ?? [])].map(([id, by]) => [by.espnId, id]),
  )
  const lines = (moves ?? []).flatMap((m) => {
    const row = at.get(m.espnId)
    const to = slots.get(m.toSlotId)
    if (!row?.player || !to) return []
    return [
      {
        player: row.player,
        from: shortSlot(row.slot),
        to: shortSlot(to.slot),
        comesIn: row.kind === 'bench' && to.kind === 'starter',
        takes: at.get(leaves.get(m.espnId) ?? NaN)?.player ?? null,
      },
    ]
  })
  const open = (guard?.out ?? []).flatMap((o) => {
    const row = o.in ? undefined : at.get(o.espnId)
    return row?.player
      ? [{ player: row.player, slotId: row.slotId, slot: row.slot }]
      : []
  })
  const bench =
    open.length === 1 && lines.length === 0
      ? lineup.rows.flatMap((r) => {
          const p = r.kind === 'bench' ? r.player : null
          if (!p) return []
          const why = isOut(p.injury)
            ? 'Out'
            : p.games?.length === 0
              ? 'No game'
              : p.lock.locked || hasBegun(p, now)
                ? 'Locked'
                : `Not ${open[0].slot}`
          return [{ player: p, why }]
        })
      : []
  const starts = (id: number | undefined, slotId: number) => {
    const p = id === undefined ? undefined : at.get(id)?.player
    return (
      slots.get(slotId)?.kind === 'starter' &&
      p !== undefined &&
      p !== null &&
      !isOut(p.injury) &&
      p.games?.length !== 0
    )
  }
  const goes = new Map((moves ?? []).map((m) => [m.espnId, m.toSlotId]))
  const men = [...at]
  return {
    moves,
    lines,
    open,
    bench,
    locksAt: guard?.locksAt ?? null,
    landsOn: lineup.period.period,
    playing: {
      was: men.filter(([id, r]) => starts(id, r.slotId)).length,
      will: men.filter(([id, r]) => starts(id, goes.get(id) ?? r.slotId))
        .length,
    },
  }
}

/** "41 min", "1 hr 5 min": how long is left. */
export function leftText(ms: number): string {
  const minutes = Math.max(1, Math.ceil(ms / 60_000))
  const hours = Math.floor(minutes / 60)
  return hours === 0
    ? `${minutes} min`
    : [`${hours} hr`, minutes % 60 && `${minutes % 60} min`]
        .filter(Boolean)
        .join(' ')
}
