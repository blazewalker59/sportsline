/**
 * How a league's Available players are browsed (CONTEXT.md, "Available
 * players"): narrowed by a search and a position, laid out in stat tables
 * (one, or baseball's batters and pitchers), sorted by a column and shown
 * a page at a time. The web's Players tab (components/fantasy/Available*)
 * and `GET /api/v1/fantasy/{leagueId}/players` (docs/adr/0013) both run
 * these, so they browse alike. Pure.
 */

import { z } from 'zod'
import { boxCell, boxColumns, boxValue, playerColumns } from './boxScore'
import { categoryValue, formatCategory, isRate } from './categories'
import { isPitcher, isPitching, searchAvailable } from './freeAgents'
import { POSITIONS } from './positions'
import type { fantasyPlayersSchema } from '@/lib/api/schemas'
import type { BoxColumn } from './boxScore'
import type { LeagueCategory } from './categories'
import type { AvailablePlayer, AvailablePlayers, SpanStats } from './freeAgents'
import type { FantasySport } from './sports'

/** How many rows a table shows at a time; the rest a page (or tap) away. */
export const AVAILABLE_PAGE = 50

/** One of a table's columns: its header, its cell, and what it sorts by. */
export interface StatColumn {
  key: string
  label: string
  /** Lower is better (turnovers, ERA): sorted lowest first. */
  reverse?: boolean
  cell: (p: AvailablePlayer, span: SpanStats | null) => string
  value: (p: AvailablePlayer, span: SpanStats | null) => number | null
}

const DASH = '–'
const pts = (n: number | null) => (n === null ? '—' : n.toFixed(1))

/** Each position among the Players, those sharing a name merged (OF). */
export function availablePositions(
  sport: FantasySport,
  players: ReadonlyArray<AvailablePlayer>,
): Array<{ label: string; ids: Array<number> }> {
  const groups: Array<{ label: string; ids: Array<number> }> = []
  const ids = [
    ...new Set(
      players.flatMap((p) => (p.positionId === null ? [] : [p.positionId])),
    ),
  ].sort((a, b) => a - b)
  for (const id of ids) {
    const label = POSITIONS[sport][id] ?? `Pos ${id}`
    const group = groups.find((g) => g.label === label)
    if (group) group.ids.push(id)
    else groups.push({ label, ids: [id] })
  }
  return groups
}

/** A Category's column: per game (basketball) or a box score's (totals). */
function categoryColumn(
  sport: FantasySport,
  c: LeagueCategory,
  box: BoxColumn,
  perGame: boolean,
): StatColumn {
  if (!perGame)
    return {
      key: String(c.statId),
      label: box.label,
      reverse: c.reverse,
      cell: (_p, s) => (s?.stats ? boxCell(sport, box, s.stats) : DASH),
      value: (_p, s) => (s?.stats ? boxValue(sport, box, s.stats) : null),
    }
  const value = (s: SpanStats | null) => {
    const n = s?.stats ? categoryValue(sport, c.statId, s.stats) : null
    return n !== null && Number.isFinite(n) ? n : null
  }
  return {
    key: String(c.statId),
    label: c.label,
    reverse: c.reverse,
    cell: (_p, s) => {
      const n = value(s)
      if (n === null) return DASH
      return isRate(sport, c.statId)
        ? formatCategory(sport, c.statId, n)
        : n.toFixed(1)
    },
    value: (_p, s) => value(s),
  }
}

/** What a list's Players are weighed by besides their stats. */
function standingColumns(available: AvailablePlayers): Array<StatColumn> {
  if (available.order === 'projected')
    return [
      {
        key: 'proj',
        label: 'Proj',
        cell: (p) => pts(p.projected),
        value: (p) => p.projected,
      },
    ]
  return [
    {
      key: 'owned',
      label: 'Rost%',
      cell: (p) => (p.owned === null ? DASH : p.owned.toFixed(1)),
      value: (p) => p.owned,
    },
    {
      key: 'change',
      label: '+/−',
      cell: (p) =>
        p.ownedChange === null
          ? DASH
          : `${p.ownedChange > 0 ? '+' : ''}${p.ownedChange.toFixed(1)}`,
      value: (p) => p.ownedChange,
    },
  ]
}

/**
 * The tables a list shows: one in basketball and points leagues, a
 * batters' and a pitchers' in baseball, each with its own columns.
 */
export function availableTables(
  sport: FantasySport,
  available: AvailablePlayers,
  players: ReadonlyArray<AvailablePlayer>,
): Array<{
  title: string | null
  players: Array<AvailablePlayer>
  columns: Array<StatColumn>
}> {
  const standing = standingColumns(available)
  const categories = available.categories
  if (!categories) {
    const points: Array<StatColumn> = [
      {
        key: 'fpts',
        label: 'FPTS',
        cell: (_p, s) => pts(s?.points ?? null),
        value: (_p, s) => s?.points ?? null,
      },
      {
        key: 'avg',
        label: 'Avg',
        cell: (_p, s) => pts(s?.average ?? null),
        value: (_p, s) => s?.average ?? null,
      },
    ]
    return [
      { title: null, players: [...players], columns: [...points, ...standing] },
    ]
  }
  const perGame = available.perGame === true
  const columnsOf = (categoriesToShow: ReadonlyArray<LeagueCategory>) => {
    const cats = playerColumns(sport, categoriesToShow)
    const boxes = boxColumns(sport, cats)
    // Keep the sortable shooting percentages alongside per-game volume.
    const shooting: Array<StatColumn> = []
    if (sport === 'basketball' && perGame) {
      for (const { made, attempts, label } of boxes) {
        if (made === undefined || attempts === undefined) continue
        shooting.push({
          key: `${made}/${attempts}`,
          label,
          cell: (_p, s) => {
            const shots = s?.stats?.[attempts]
            return shots === undefined
              ? DASH
              : `${(s?.stats?.[made] ?? 0).toFixed(1)}/${shots.toFixed(1)}`
          },
          value: (_p, s) =>
            s?.stats?.[attempts] === undefined ? null : (s.stats[made] ?? 0),
        })
      }
    }
    return [
      ...cats.map((c, i) => categoryColumn(sport, c, boxes[i], perGame)),
      ...shooting,
      ...standing,
    ]
  }
  if (sport !== 'baseball')
    return [
      { title: null, players: [...players], columns: columnsOf(categories) },
    ]
  // One pass over the pool, each side in its order.
  const batters: Array<AvailablePlayer> = []
  const pitchers: Array<AvailablePlayer> = []
  for (const p of players)
    (isPitcher(sport, p.positionId) ? pitchers : batters).push(p)
  const tables = [
    {
      title: 'Batters',
      players: batters,
      columns: columnsOf(categories.filter((c) => !isPitching(c.statId))),
    },
    {
      title: 'Pitchers',
      players: pitchers,
      columns: columnsOf(categories.filter((c) => isPitching(c.statId))),
    },
  ]
  return tables.filter((t) => t.players.length > 0)
}

/** Players by a column, best first (lowest first where lower is better). */
export function sortedBy(
  players: ReadonlyArray<AvailablePlayer>,
  column: StatColumn,
  span: 'season' | 'recent',
  flipped: boolean,
): Array<AvailablePlayer> {
  const lowFirst = Boolean(column.reverse) !== flipped
  return [...players]
    .map((p, i) => ({ p, i, n: column.value(p, p.stats?.[span] ?? null) }))
    .sort((a, b) => {
      // Nothing to compare goes last, either way.
      if (a.n === null || b.n === null)
        return a.n === b.n ? a.i - b.i : a.n === null ? 1 : -1
      return (lowFirst ? a.n - b.n : b.n - a.n) || a.i - b.i
    })
    .map((x) => x.p)
}

const flag = z
  .union([z.boolean(), z.enum(['true', 'false', '1', '0'])])
  .transform((v) => v === true || v === 'true' || v === '1')

/** What the Players tab's controls choose, as query parameters. */
export const availableViewInput = z
  .object({
    /** The search box: every word starts a word of the name or Team. */
    q: z.string().max(60).default(''),
    /** A position's label as `positions` lists it ("PG", "OF"); else all. */
    position: z.string().max(20).optional(),
    /** `all` has rostered Players too, each with `rosteredBy`. */
    who: z.enum(['available', 'all']).default('available'),
    /** Stats over the season, or lately (`recentLabel`). */
    span: z.enum(['season', 'recent']).default('season'),
    /** A column's `key` to sort each table by (tables without it keep their order). */
    sort: z.string().max(20).optional(),
    /** The other way round from the column's best-first. */
    flipped: flag.default(false),
    /** Rows to skip in each table, and how many to show. */
    offset: z.coerce.number().int().min(0).max(1000).default(0),
    limit: z.coerce
      .number()
      .int()
      .min(1)
      .max(AVAILABLE_PAGE * 6)
      .default(AVAILABLE_PAGE),
  })
  .meta({ id: 'FantasyPlayersInput' })

/** `GET /api/v1/fantasy/{leagueId}/players`: one page of the Players tab. */
export type AvailableView = z.output<typeof fantasyPlayersSchema>

/** One page of a league's Available players, browsed as the web browses them. */
export function availableView(
  sport: FantasySport,
  provider: 'espn' | 'sleeper',
  available: AvailablePlayers,
  input: z.output<typeof availableViewInput>,
): AvailableView {
  const pool =
    input.who === 'all'
      ? available.players
      : available.players.filter((p) => !p.rosteredBy)
  const positions = availablePositions(sport, pool)
  const chosen = positions.find((g) => g.label === input.position) ?? null
  const found = searchAvailable(pool, input.q, chosen?.ids ?? null)
  // Lately's stats only where the list has them, as the web's picker.
  const span = available.recentLabel ? input.span : 'season'
  const tables = availableTables(sport, available, found).map((t) => {
    const by = input.sort
      ? (t.columns.find((c) => c.key === input.sort) ?? null)
      : null
    const rows = by ? sortedBy(t.players, by, span, input.flipped) : t.players
    return {
      title: t.title,
      columns: t.columns.map((c) => ({
        key: c.key,
        label: c.label,
        reverse: Boolean(c.reverse),
      })),
      sort: by?.key ?? null,
      total: rows.length,
      players: rows.slice(input.offset, input.offset + input.limit).map((p) => {
        const s = p.stats?.[span] ?? null
        return {
          ...p,
          cells: Object.fromEntries(
            t.columns.map((c) => [c.key, c.cell(p, s)]),
          ),
        }
      }),
    }
  })
  return {
    provider,
    sport,
    order: available.order,
    recentLabel: available.recentLabel ?? null,
    perGame: available.perGame === true,
    who: input.who,
    rosteredMissing: available.rosteredMissing === true,
    positions,
    position: chosen?.label ?? null,
    span,
    found: found.length,
    tables,
    offset: input.offset,
    limit: input.limit,
    more: tables.some((t) => t.total > input.offset + input.limit),
  }
}
