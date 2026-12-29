/**
 * Writes native/tests/fixtures/lineup-best.json: small random Lineups and
 * what `bestLineup` makes of each. The server and the iPhone app are both
 * tested against it, so Lineup guard names who Quick lineup will put in.
 * `bun scripts/lineup-best-cases.ts`
 */

import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { caseLineup } from '../src/__tests__/helpers/lineupCases'
import { bestLineup } from '../src/lib/fantasy/best'
import type { BestCase } from '../src/__tests__/helpers/lineupCases'

let x = 11n
const roll = (n: number) => {
  x = BigInt.asUintN(64, x ^ (x << 13n))
  x ^= x >> 7n
  x = BigInt.asUintN(64, x ^ (x << 17n))
  return Number(x % BigInt(n))
}
const NOW = 1000
const INJURIES = [
  'OUT',
  'OUT',
  'SUSPENSION',
  'INJURY_RESERVE',
  'TEN_DAY_DL',
  'PATERNITY',
  'DOUBTFUL',
  'QUESTIONABLE',
  'DAY_TO_DAY',
]
const STARTING = [0, 1, 2, 3, 4, 5, 6, 11, 11]

const cases = Array.from({ length: 120 }, (_, n): BestCase => {
  const starting = STARTING.filter(() => roll(4) > 0)
  const by = ['projected', 'average', null][n % 3]
  let id = 0
  const man = (slot: number): BestCase['rows'][number] => {
    if (slot !== 12 && roll(9) === 0) return { slot, id: null }
    id += 1
    const figure = roll(9) === 0 ? null : roll(5000) / 100
    return {
      slot,
      id,
      injury: roll(3) === 0 ? INJURIES[roll(INJURIES.length)] : null,
      locked: roll(8) === 0,
      games: Array.from({ length: [0, 1, 1, 1, 2][roll(5)] }, () => ({
        startsAt: roll(9) === 0 ? 900 : 1100 + roll(5),
        tbd: roll(12) === 0,
      })),
      projected: by === 'projected' ? figure : null,
      average: by === 'average' ? figure : null,
      to: [...new Set([...starting, 12])].filter(
        (s) => s !== slot && (s === 12 || roll(5) < 2),
      ),
    }
  }
  const rows = [
    ...starting.map(man),
    ...Array.from({ length: 2 + roll(4) }, () => man(12)),
    ...(roll(2) === 0 ? [man(13)] : []),
  ]
  const one: Omit<BestCase, 'steps'> = {
    now: NOW,
    rows,
    owned: rows.flatMap((r) =>
      r.id === null || roll(6) === 0 ? [] : [[r.id, roll(1000) / 10]],
    ),
  }
  const { lineup, owned } = caseLineup(one)
  return {
    ...one,
    steps: bestLineup(lineup, owned, NOW)!.map((s) => [s.espnId, s.toSlotId]),
  }
})
writeFileSync(
  join(import.meta.dirname, '../native/tests/fixtures/lineup-best.json'),
  `[\n${cases.map((c) => JSON.stringify(c)).join(',\n')}\n]\n`,
)
