/**
 * The compact Lineups in native/tests/fixtures/lineup-best.json, and one as
 * the API gives it.
 */

import type { FantasyLineup } from '@/lib/fantasy/lineup'
import { slotKind } from '@/lib/fantasy/lineup'
import { slotName } from '@/lib/fantasy/sports'

export interface CaseMan {
  slot: number
  /** Null: an empty place. */
  id: number | null
  injury?: string | null
  locked?: boolean
  games?: Array<{ startsAt: number; tbd: boolean }>
  projected?: number | null
  average?: number | null
  to?: Array<number>
  name?: string
}

export interface BestCase {
  now: number
  rows: Array<CaseMan>
  owned: Array<[number, number] | Array<number>>
  steps: Array<Array<number>>
}

/** A basketball Lineup for period 1. */
export function caseLineup(c: Pick<BestCase, 'rows' | 'owned'>): {
  lineup: FantasyLineup
  owned: Map<number, number>
} {
  const period = { period: 1, date: '2027-01-08' }
  const landsOn = { ...period, isNow: true }
  const kind = (slot: number) => slotKind('basketball', slot)
  const slots = [...new Set([...c.rows.map((r) => r.slot), 12])].map(
    (slotId) => ({
      slotId,
      slot: slotName('basketball', slotId),
      kind: kind(slotId),
      count: c.rows.filter((r) => r.slot === slotId).length,
    }),
  )
  return {
    owned: new Map(c.owned.map(([id, share]) => [id, share])),
    lineup: {
      period,
      periods: {
        unit: 'day',
        current: period,
        last: { ...period, period: 90 },
      },
      revision: 'r1',
      editable: true,
      readOnlyReason: null,
      slots,
      rows: c.rows.map((r) => ({
        slotId: r.slot,
        slot: slotName('basketball', r.slot),
        kind: kind(r.slot),
        player:
          r.id === null
            ? null
            : {
                espnId: r.id,
                name: r.name ?? `Player ${r.id}`,
                slot: slotName('basketball', r.slot),
                slotId: r.slot,
                positionId: null,
                starter: kind(r.slot) === 'starter',
                points: null,
                projected: r.projected ?? null,
                average: r.average ?? null,
                proTeamId: null,
                injury: r.injury ?? null,
                lock: {
                  locked: r.locked ?? false,
                  reason: null,
                  at:
                    r.games?.find((g) => !g.tbd) === undefined
                      ? null
                      : new Date(
                          r.games.find((g) => !g.tbd)!.startsAt,
                        ).toISOString(),
                },
                moves: r.locked
                  ? []
                  : (r.to ?? []).map((slotId) => ({ slotId, landsOn })),
                games: (r.games ?? []).map((g) => ({
                  ...g,
                  opponent: null,
                  home: true,
                })),
              },
      })),
      adds: { open: true, until: null },
    },
  }
}
