/**
 * A League's Standings (CONTEXT.md, "Standings"), from ESPN for every
 * League, whatever its Source. ESPN gives each team's record and its place
 * in its conference, tiebreaks applied; the tables and where the playoffs
 * cut off are worked out here.
 */

import { getJson as jsonFrom } from '../pool'
import { ESPN_PATHS } from './common'
import type { League } from '@/lib/model/types'
import { isCollege } from '@/lib/model/types'

interface EspnStat {
  type?: string
  value?: number
  displayValue?: string
}

export interface EspnStandingsGroup {
  name?: string
  abbreviation?: string
  shortName?: string
  children?: Array<EspnStandingsGroup>
  standings?: {
    seasonDisplayName?: string
    entries?: Array<{
      team: {
        id: string
        displayName?: string
        shortDisplayName?: string
        abbreviation?: string
        logos?: Array<{ href?: string }>
      }
      stats?: Array<EspnStat>
    }>
  }
}

export interface EspnRankings {
  rankings?: Array<{
    type?: string
    ranks?: Array<{ current?: number; team?: { id?: string } }>
  }>
}

interface Place {
  name: string
  rank: number
}

export interface StandingsTeam {
  /** ESPN's id: what the tables' rows name a team by. */
  key: string
  name: string
  /** "Nuggets"; college: "Ohio State". */
  shortName: string
  abbreviation: string
  logoUrl: string | null
  /** "24–9", or "23–10–5" in the NHL (overtime losses). */
  record: string
  /** College: the record within the conference, which orders it. */
  conferenceRecord: string | null
  /** The NHL's points. */
  points: number | null
  /** "W3" */
  streak: string | null
  /** A playoff place is certain, or gone. */
  clinched: 'in' | 'out' | null
  conference: Place | null
  division: Place | null
  /** Across the whole League; null for college. */
  overallRank: number | null
  /** College: the AP Top 25. */
  apRank: number | null
}

export interface StandingsTable {
  name: string
  rows: Array<{ key: string; rank: number; gamesBack: string | null }>
  /** Where the playoffs cut off, if the season ended today. */
  cuts: Array<{ after: number; label: string }>
}

export interface SourceStandings {
  /** "2026-27" */
  season: string | null
  teams: Array<StandingsTeam>
  views: Array<{
    id: 'conference' | 'division' | 'overall' | 'ranking'
    label: string
    tables: Array<StandingsTable>
  }>
}

/** The places in a conference that make the playoffs. */
const CUTS: Partial<Record<League, StandingsTable['cuts']>> = {
  nba: [
    { after: 6, label: 'Playoffs' },
    { after: 10, label: 'Play-in' },
  ],
  nfl: [{ after: 7, label: 'Playoffs' }],
  mlb: [{ after: 6, label: 'Playoffs' }],
}
/** The NHL's: three from each division, then two more from the conference. */
const NHL_DIVISION_PLACES = 3
const NHL_WILD_CARDS = 2

/** ESPN's marks for a team that's in. A play-in place isn't one. */
const IN = new Set(['w', 'x', 'y', 'z', 'p', '*'])

interface Line {
  team: StandingsTeam
  conference: string
  division: string | null
  seed: number
  wins: number
  losses: number
  pct: number
  games: number
  regulationWins: number
  difference: number
}

const dashed = (s: string) => s.replaceAll('-', '–')

/** "American League East" is "AL East"; "Atlantic Division" is "Atlantic". */
const shortDivision = (name: string) =>
  name
    .replace('American League', 'AL')
    .replace('National League', 'NL')
    .replace(/ Division$/, '')

function gamesBack(line: Line, leader: Line): string {
  const back = (leader.wins - line.wins + (line.losses - leader.losses)) / 2
  return back <= 0 ? '–' : String(back)
}

function lineOf(
  league: League,
  entry: NonNullable<
    NonNullable<EspnStandingsGroup['standings']>['entries']
  >[number],
  conference: string,
  division: string | null,
): Line {
  const stat = (type: string) => entry.stats?.find((s) => s.type === type)
  const n = (type: string) => stat(type)?.value ?? 0
  const text = (type: string) => stat(type)?.displayValue || null
  // By division, ESPN leaves out the NBA's "24-9" but not its two halves.
  const total =
    text('total')?.split(',')[0] ??
    [n('wins'), n('losses'), n('ties')]
      .slice(0, n('ties') > 0 ? 3 : 2)
      .join('-')
  const [w = 0, l = 0, other = 0] = total.split('-').map(Number)
  const nhl = league === 'nhl'
  const games = w + l + other
  const streak = text('streak')
  const mark = text('clincher')
  return {
    conference,
    division,
    seed: n('playoffseed') || Number.MAX_SAFE_INTEGER,
    wins: w,
    losses: l,
    games,
    pct: games === 0 ? 0 : (w + (nhl ? 0 : other / 2)) / games,
    regulationWins: n('regwins'),
    difference: n('pointdifferential'),
    team: {
      key: entry.team.id,
      name: entry.team.displayName ?? '',
      shortName: entry.team.shortDisplayName ?? entry.team.displayName ?? '',
      abbreviation: entry.team.abbreviation ?? '',
      logoUrl: entry.team.logos?.[0]?.href ?? null,
      record: dashed(total),
      conferenceRecord: isCollege(league)
        ? dashed(text('vsconf') ?? '0-0')
        : null,
      points: nhl ? n('points') : null,
      streak: streak && /^[A-Z]+[1-9]/.test(streak) ? streak : null,
      clinched: !mark
        ? null
        : mark === 'e'
          ? 'out'
          : IN.has(mark)
            ? 'in'
            : null,
      conference: null,
      division: null,
      overallRank: null,
      apRank: null,
    },
  }
}

/** ESPN's standings (by division) as tables; null when there are none. */
export function parseStandings(
  league: League,
  root: EspnStandingsGroup,
  rankings: EspnRankings | null = null,
): SourceStandings | null {
  const college = isCollege(league)
  const lines: Array<Line> = []
  let season: string | null = null
  const read = (
    g: EspnStandingsGroup,
    conference: string,
    division: string | null,
  ) => {
    season ??= g.standings?.seasonDisplayName ?? null
    for (const e of g.standings?.entries ?? [])
      lines.push(lineOf(league, e, conference, division))
  }
  for (const c of root.children ?? []) {
    const name = (college ? c.shortName : c.abbreviation) ?? c.name ?? ''
    read(c, name, null)
    for (const d of c.children ?? [])
      // A college conference is one table, however it's divided.
      read(d, name, college ? null : shortDivision(d.name ?? ''))
  }
  if (lines.length === 0) return null

  const table = (
    name: string,
    of: ReadonlyArray<Line>,
    cuts: StandingsTable['cuts'] = [],
  ): StandingsTable => {
    // The most games over .500: a division's winner can be seeded above
    // a team with a better record.
    const leader = of.reduce((a, b) =>
      b.wins - b.losses > a.wins - a.losses ? b : a,
    )
    return {
      name,
      rows: of.map((l, i) => ({
        key: l.team.key,
        rank: i + 1,
        // The NHL counts points, a college conference its own Games.
        gamesBack: league === 'nhl' || college ? null : gamesBack(l, leader),
      })),
      cuts: cuts.filter((c) => c.after < of.length),
    }
  }
  const grouped = (by: (l: Line) => string | null) => {
    const out = new Map<string, Array<Line>>()
    for (const l of [...lines].sort((a, b) => a.seed - b.seed)) {
      const name = by(l)
      if (name) out.set(name, [...(out.get(name) ?? []), l])
    }
    // As ESPN lists them, not by who's first.
    const order = [...new Set(lines.map(by))]
    return [...out].sort(([a], [b]) => order.indexOf(a) - order.indexOf(b))
  }

  const conferences = grouped((l) => l.conference)
  const divisions = grouped((l) => l.division)
  for (const [name, of] of conferences)
    of.forEach((l, i) => (l.team.conference = { name, rank: i + 1 }))
  for (const [name, of] of divisions)
    of.forEach((l, i) => (l.team.division = { name, rank: i + 1 }))

  const teams = lines.map((l) => l.team)
  if (college) {
    const byKey = new Map(lines.map((l) => [l.team.key, l]))
    const ranked = (
      rankings?.rankings?.find((r) => r.type === 'ap')?.ranks ?? []
    ).flatMap((r) => {
      const line = byKey.get(r.team?.id ?? '')
      if (!line || !r.current) return []
      line.team.apRank = r.current
      return [{ key: line.team.key, rank: r.current, gamesBack: null }]
    })
    return {
      season,
      teams,
      views: [
        {
          id: 'conference',
          label: 'Conference',
          tables: conferences.map(([name, of]) => table(name, of)),
        },
        ...(ranked.length > 0
          ? [
              {
                id: 'ranking' as const,
                label: 'Top 25',
                tables: [{ name: 'AP Top 25', rows: ranked, cuts: [] }],
              },
            ]
          : []),
      ],
    }
  }

  const overall = [...lines].sort((a, b) =>
    league === 'nhl'
      ? (b.team.points ?? 0) - (a.team.points ?? 0) ||
        a.games - b.games ||
        b.regulationWins - a.regulationWins ||
        b.difference - a.difference
      : b.pct - a.pct || b.difference - a.difference,
  )
  overall.forEach((l, i) => (l.team.overallRank = i + 1))

  const conferenceTables =
    league === 'nhl'
      ? conferences.flatMap(([name, of]) => {
          const own = divisions.filter(([d]) =>
            of.some((l) => l.division === d),
          )
          const placed = own.map(([d, x]) =>
            table(d, x.slice(0, NHL_DIVISION_PLACES)),
          )
          const rest = of.filter(
            (l) => (l.team.division?.rank ?? 0) > NHL_DIVISION_PLACES,
          )
          if (rest.length === 0) return placed
          return [
            ...placed,
            table(`${name} wild card`, rest, [
              { after: NHL_WILD_CARDS, label: 'Playoffs' },
            ]),
          ]
        })
      : conferences.map(([name, of]) => table(name, of, CUTS[league]))
  return {
    season,
    teams,
    views: [
      {
        id: 'conference',
        label: league === 'mlb' ? 'League' : 'Conference',
        tables: conferenceTables,
      },
      {
        id: 'division',
        label: 'Division',
        tables: divisions.map(([name, of]) => table(name, of)),
      },
      { id: 'overall', label: 'Overall', tables: [table('Overall', overall)] },
    ],
  }
}

/** Someone's waiting on the page: one quick try. */
const getJson = jsonFrom('ESPN', { attempts: 1, timeoutMs: 4_000 })

export async function fetchStandings(
  league: League,
  get: <T>(url: string) => Promise<T> = getJson,
): Promise<SourceStandings | null> {
  const path = ESPN_PATHS[league]
  const [root, rankings] = await Promise.all([
    get<EspnStandingsGroup>(
      `https://site.api.espn.com/apis/v2/sports/${path}/standings?level=3`,
    ),
    // The conferences stand without the Top 25.
    isCollege(league)
      ? get<EspnRankings>(
          `https://site.api.espn.com/apis/site/v2/sports/${path}/rankings`,
        ).catch(() => null)
      : null,
  ])
  return parseStandings(league, root, rankings)
}
