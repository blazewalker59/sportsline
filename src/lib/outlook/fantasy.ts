/**
 * A Matchup's part of the Outlook: who starts in a live Game on each side,
 * what they've brought, and the Categories a Starter there could still
 * turn. Pure.
 */

import type { z } from 'zod'
import type { outlookMatchupSchema } from '@/lib/api/schemas'
import type { LineupPlayer, MatchupView } from '@/lib/fantasy/matchup'
import { isRate } from '@/lib/fantasy/categories'
import { isPitching } from '@/lib/fantasy/freeAgents'

export type OutlookCategory = z.output<
  typeof outlookMatchupSchema
>['categories'][number]

export const pointsText = (n: number) => n.toFixed(1)

/** ESPN's and Sleeper's words for someone who isn't playing. */
const SIDELINED =
  /^(?:out|injury_reserve|ir|suspension|suspended|sus|pup|day_injured_reserve|(?:seven|ten|fifteen|sixty)_day_(?:dl|il))$/i

/** Someone whose stats count and who's there to get some. */
export function isPlaying(p: LineupPlayer): boolean {
  if (!p.starter) return false
  if (!p.injury || !SIDELINED.test(p.injury)) return true
  // Hurt during the Game: what they did still counts.
  return Boolean(p.points) || Object.values(p.dayStats ?? {}).some(Boolean)
}

/** A Starter's line in a category league: "24 PTS · 3 3PM · 7 REB". */
export function categoryLine(p: LineupPlayer): string {
  const line = p.dayLine ?? []
  const counts = line.filter((d) => d.label !== 'FG' && d.label !== 'FT')
  const first = counts.filter((d) => d.label === 'PTS')
  const rest = counts.filter((d) => d.label !== 'PTS')
  return (
    [...first, ...rest]
      .slice(0, 3)
      .map((d) => (d.label === 'H/AB' ? d.value : `${d.value} ${d.label}`))
      .join(' · ') || '—'
  )
}

/**
 * How much of a stat one Player might add in a night: past this, "40 more
 * to lead AST" says nothing. A stat not listed isn't asked for.
 */
const REACH: Record<MatchupView['sport'], Readonly<Record<string, number>>> = {
  football: {},
  basketball: {
    PTS: 30,
    REB: 12,
    AST: 10,
    '3PM': 5,
    STL: 3,
    BLK: 3,
    OREB: 4,
    DREB: 9,
    FGM: 10,
    FTM: 8,
    TO: 3,
    PF: 3,
  },
  baseball: { H: 3, R: 3, HR: 1, RBI: 4, SB: 2, TB: 6, BB: 3, K: 9, SO: 2 },
}

const isPitcher = (p: LineupPlayer) => /^(?:P|SP|RP)$/.test(p.slot)

/**
 * The Categories these Starters could still turn, nearest first, each with
 * the Starter doing most for it. One where more wins: how many more take
 * the lead. One where fewer does (turnovers): how many they can still
 * afford and keep it; one already lost there is only the opponent's to give
 * back, so there's nothing to ask for. A rate (FG%) isn't a number to get.
 */
export function openCategories(
  m: MatchupView,
  starters: ReadonlyArray<LineupPlayer>,
): Array<OutlookCategory & { player: LineupPlayer }> {
  if (!m.opponent) return []
  return (m.categories ?? [])
    .flatMap((c) => {
      const reach = REACH[m.sport][c.label]
      const { mineValue: mine, opponentValue: theirs } = c
      if (!reach || isRate(m.sport, c.statId) || mine == null || theirs == null)
        return []
      const left = c.reverse ? theirs - mine - 1 : theirs - mine + 1
      // Fewer wins: only a lead can be held. More wins: only one not held
      // can be taken.
      if (left < (c.reverse ? 0 : 1) || left > reach) return []
      const able = starters.filter(
        (p) => m.sport !== 'baseball' || isPitcher(p) === isPitching(c.statId),
      )
      if (able.length === 0) return []
      const has = (p: LineupPlayer) => p.dayStats?.[c.statId] ?? 0
      const player = able.reduce((a, b) => (has(b) > has(a) ? b : a))
      return [
        {
          near: left / reach,
          player,
          label: c.label,
          score: `${c.mine}–${c.opponent}`,
          figure: `${left} ${c.reverse ? 'left' : 'more'}`,
          detail: `to lead ${c.label}`,
        },
      ]
    })
    .sort((a, b) => a.near - b.near)
    .map(({ near: _, ...c }) => c)
}

// ─── Which way a stat pulls ───────────────────────────────────────────────

/** A Leg's stat as category leagues know it. */
const AS_CATEGORIES: Readonly<Record<string, ReadonlyArray<string>>> = {
  pts: ['PTS'],
  reb: ['REB', 'OREB', 'DREB'],
  ast: ['AST'],
  '3PM': ['3PM', 'PTS'],
  blk: ['BLK'],
  stl: ['STL'],
  'P+R+A': ['PTS', 'REB', 'AST'],
  hits: ['H', 'AVG', 'TB', 'OBP', 'OPS', 'SLG'],
  'H+R+RBI': ['H', 'R', 'RBI'],
  K: ['K', 'K/9'],
}

/** Thrown away for points; every other stat we follow earns some. */
const COSTS = new Set(['INT'])
/** Worth nothing in themselves. */
const NEUTRAL = new Set(['pass att', 'rush att'])

/**
 * What more of a stat does for the Fantasy side starting the Player: helps
 * (1), hurts (−1), or nothing (0).
 */
export function pullOf(m: MatchupView, stat: string): -1 | 0 | 1 {
  if (NEUTRAL.has(stat)) return 0
  if (COSTS.has(stat)) return -1
  if (!m.categories) return 1
  const names = AS_CATEGORIES[stat] ?? []
  return m.categories.some((c) => !c.reverse && names.includes(c.label)) ? 1 : 0
}

/** "Up 13.5", "Down 5–4", "Tied 4–4"; on a bye, their own points. */
export function matchupValue(m: MatchupView): string {
  if (!m.opponent) return scoreText(m, m.mine.score)
  const a = m.mine.score
  const b = m.opponent.score
  const lead = Math.round((a - b) * 10) / 10
  const word = lead > 0 ? 'Up' : lead < 0 ? 'Down' : 'Tied'
  if (m.categories) return `${word} ${a}–${b}`
  return lead === 0 ? word : `${word} ${pointsText(Math.abs(lead))}`
}

export const scoreText = (m: MatchupView, score: number) =>
  m.categories ? String(score) : pointsText(score)
