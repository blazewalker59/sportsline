/**
 * The Viewer's Sleeper Lineup as an ESPN one reads (fantasy/lineup.ts), so
 * Lineup guard can look at both the same way (docs/adr/0019). Sleeper has
 * no way to set one: this is never shown as one that can be. Football
 * only, each Player locking as their Game starts. Pure.
 */

import { gamesByTeam, slotKind } from '../lineup'
import { slotName } from '../sports'
import type { FantasyLineup, LineupEntry } from '../lineup'
import type { LineupPlayer } from '../matchup'
import type { WireProSchedule } from '../proSchedule'

const BENCH = 20
const FLEX = 23
const SUPER_FLEX = 7

/** The starting slots each position fits, by ESPN's ids (read.ts `SLOTS`). */
const FITS: Record<number, ReadonlyArray<number>> = {
  1: [0, SUPER_FLEX],
  2: [2, 3, FLEX, SUPER_FLEX],
  3: [4, 3, 5, FLEX, SUPER_FLEX],
  4: [6, 5, FLEX, SUPER_FLEX],
  5: [17],
  16: [16],
}

export function sleeperLineup(input: {
  lineup: ReadonlyArray<LineupPlayer>
  /** Sleeper ids on the taxi squad, who can't start from there. */
  taxi: ReadonlyArray<string>
  week: number
  schedule: WireProSchedule
  now: number
}): FantasyLineup {
  const { week, now } = input
  const period = { period: week, date: null }
  const landsOn = { ...period, isNow: true }
  const gamesOf = gamesByTeam(input.schedule, week)
  const taxi = new Set(input.taxi)
  // A slot we have no name for (defensive players') has its Starter on the
  // bench's: they're left out, neither warned of nor brought in.
  const men = input.lineup.filter(
    (p) =>
      !taxi.has(p.sourcePlayerId ?? '') &&
      p.starter === (slotKind('football', p.slotId) === 'starter'),
  )
  const starting = new Set(men.filter((p) => p.starter).map((p) => p.slotId))
  const entry = (p: LineupPlayer): LineupEntry => {
    const { breakdown: _b, dayStats: _d, owned: _o, ...shown } = p
    const games =
      (p.proTeamId === null ? undefined : gamesOf.get(p.proTeamId)) ?? []
    const at = games.find((g) => !g.tbd)?.startsAt
    const locked = at !== undefined && at <= now
    const fits = [...(FITS[p.positionId ?? -1] ?? []), BENCH]
    return {
      ...shown,
      average: null,
      lock: {
        locked,
        reason: locked ? 'game_started' : null,
        at: at === undefined ? null : new Date(at).toISOString(),
      },
      moves:
        locked || slotKind('football', p.slotId) === 'ir'
          ? []
          : fits
              .filter((s) => s !== p.slotId && (s === BENCH || starting.has(s)))
              .map((slotId) => ({ slotId, landsOn })),
      games,
    }
  }
  const ids = [...new Set([...men.map((p) => p.slotId), BENCH])]
  return {
    period,
    periods: { unit: 'week', current: period, last: period },
    revision: '',
    editable: true,
    readOnlyReason: null,
    slots: ids.map((slotId) => ({
      slotId,
      slot: slotName('football', slotId),
      kind: slotKind('football', slotId),
      count: men.filter((p) => p.slotId === slotId).length,
    })),
    rows: men.map((p) => ({
      slotId: p.slotId,
      slot: p.slot,
      kind: slotKind('football', p.slotId),
      player: entry(p),
    })),
    adds: { open: true, until: null },
  }
}
