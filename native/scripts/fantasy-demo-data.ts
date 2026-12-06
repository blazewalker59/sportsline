/**
 * Regenerates the demo's fixture Matchups (native/src/demo/fantasy/*.json) from the web's own
 * ESPN test fixtures, read by the web's own `readMatchup`, so the native Matchup pane is checked
 * against the same data the web's Matchup sheet is:
 *
 *   bun native/scripts/fantasy-demo-data.ts
 *
 * - nfl.json: src/__tests__/fixtures/fantasy/football-matchup-2026-week-1.json (a points league,
 *   read before kickoff), played forward to a Sunday afternoon: early games final, the late
 *   window live, the night games still to come. Each Player's points come with a breakdown.
 * - nba.json: src/__tests__/fixtures/fantasy/basketball-category-matchup.json (a category
 *   league), its rosters filled out to a full Lineup in ESPN's wire shape before it's read, so
 *   the categories, today's line and the box score all come from the web's code. Each earlier
 *   day of the matchup is read the same way (`readMatchupDay`).
 * - nba-points.json: the same basketball league scored for points.
 *
 * Team abbreviations are ESPN's pro team ids (the server matches them to our Teams).
 */

import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import football from '../../src/__tests__/fixtures/fantasy/football-matchup-2026-week-1.json'
import basketball from '../../src/__tests__/fixtures/fantasy/basketball-category-matchup.json'
import { readMatchup, readMatchupDay } from '../../src/lib/fantasy/matchup'
import type { LineupPlayer, MatchupView, WireLeague } from '../../src/lib/fantasy/matchup'

const OUT = path.join(
  path.dirname(fileURLToPath(import.meta.url)),
  '../src/demo/fantasy',
)

const NFL: Record<number, string> = {
  1: 'ATL', 2: 'BUF', 3: 'CHI', 4: 'CIN', 5: 'CLE', 6: 'DAL', 7: 'DEN', 8: 'DET', 9: 'GB', 10: 'TEN', 11: 'IND',
  12: 'KC', 13: 'LV', 14: 'LAR', 15: 'MIA', 16: 'MIN', 17: 'NE', 18: 'NO', 19: 'NYG', 20: 'NYJ', 21: 'PHI', 22: 'ARI',
  23: 'PIT', 24: 'LAC', 25: 'SF', 26: 'SEA', 27: 'TB', 28: 'WSH', 29: 'CAR', 30: 'JAX', 33: 'BAL', 34: 'HOU',
}
const NBA: Record<number, string> = {
  1: 'ATL', 2: 'BOS', 3: 'NOP', 4: 'CHI', 5: 'CLE', 6: 'DAL', 7: 'DEN', 8: 'DET', 9: 'GSW', 10: 'HOU', 11: 'IND',
  12: 'LAC', 13: 'LAL', 14: 'MIA', 15: 'MIL', 16: 'MIN', 17: 'BKN', 18: 'NYK', 19: 'ORL', 20: 'PHI', 21: 'PHX',
  22: 'POR', 23: 'SAC', 24: 'SAS', 25: 'OKC', 26: 'UTA', 27: 'WAS', 28: 'TOR', 29: 'MEM', 30: 'CHA',
}

/** A stable 0..1 from a name, so the data is the same every run. */
function unit(s: string): number {
  let h = 2166136261
  for (const c of s) h = Math.imul(h ^ c.charCodeAt(0), 16777619)
  return ((h >>> 0) % 1000) / 1000
}
const r1 = (n: number) => Math.round(n * 10) / 10
const r2 = (n: number) => Math.round(n * 100) / 100

const write = (name: string, v: unknown) => {
  fs.mkdirSync(OUT, { recursive: true })
  fs.writeFileSync(path.join(OUT, name), `${JSON.stringify(v, null, 1)}\n`)
  console.log('wrote', path.join(OUT, name))
}

const ago = (mins: number) => mins // minutes before "now"; the demo stamps them

// ---------------------------------------------------------------- Football (points)

// Sunday afternoon: these teams' games are final (early window) ...
const FINAL = new Set(['DET', 'SEA', 'LAC', 'NE', 'WSH', 'IND', 'CIN', 'CLE', 'JAX', 'NYG', 'MIA', 'PIT'])
// ... these are live (the late window; the demo's Games KC–BUF and PHI–DAL among them) ...
const LIVE = new Set(['KC', 'BUF', 'PHI', 'DAL', 'LV', 'ARI', 'SF', 'LAR', 'TEN', 'HOU', 'DEN', 'ATL'])
// ... and the rest (Sunday and Monday night) are still to come.

function footballBreakdown(p: LineupPlayer, pts: number) {
  const pos = p.positionId
  const line = (label: string, value: number, points: number) => ({ statId: 0, label, value, points: r2(points) })
  if (pos === 1) {
    const yds = Math.round((pts * 0.6) / 0.04)
    const td = Math.floor((pts - yds * 0.04) / 4)
    const rush = r1(pts - yds * 0.04 - td * 4)
    return [line('Pass Yds', yds, yds * 0.04), ...(td ? [line('Pass TD', td, td * 4)] : []), ...(rush > 0 ? [line('Rush Yds', Math.round(rush * 10), rush)] : [])]
  }
  if (pos === 16) return [line('Sacks', Math.max(0, pts - 3), Math.max(0, pts - 3)), line('INT', 1, 2), line('Pts Allowed 14-17', 1, 1)]
  if (pos === 5) return [line('FG Made', Math.floor(pts / 3), Math.floor(pts / 3) * 3), line('PAT Made', pts % 3, pts % 3)]
  const td = pts >= 12 ? 1 : 0
  const rec = pos === 2 ? Math.round(1 + unit(p.name) * 3) : Math.round(3 + unit(p.name) * 5)
  const yards = Math.max(0, Math.round((pts - td * 6 - rec * 0.5) * 10))
  return [
    ...(pos === 2 ? [line('Rush Yds', Math.round(yards * 0.7), yards * 0.07), line('Rec Yds', Math.round(yards * 0.3), yards * 0.03)] : [line('Rec Yds', yards, yards * 0.1)]),
    line('Rec', rec, rec * 0.5),
    ...(td ? [line(pos === 2 ? 'Rush TD' : 'Rec TD', 1, 6)] : []),
  ]
}

function playFootball(v: MatchupView): MatchupView {
  const play = (lineup: Array<LineupPlayer>) =>
    lineup.map((p) => {
      const team = p.proTeamId ? NFL[p.proTeamId] : undefined
      const out = { ...p, teamAbbrev: team ?? null }
      if (!team || !(FINAL.has(team) || LIVE.has(team)) || p.injury === 'INJURY_RESERVE' || p.injury === 'OUT') return out
      const proj = p.projected ?? 0
      // Live: part of the way there. Final: the whole game, over or under.
      const share = LIVE.has(team) ? 0.35 + unit(p.name) * 0.5 : 0.45 + unit(`${p.name}!`) * 1.1
      // Kickers and defenses score whole points.
      const pts = p.positionId === 5 || p.positionId === 16 ? Math.max(4, Math.round(proj * share)) : r2(proj * share)
      return { ...out, points: pts, breakdown: footballBreakdown(p, pts) }
    })
  const side = (s: NonNullable<MatchupView['opponent']>, name: string, abbrev: string, record: string) => {
    const lineup = play(s.lineup)
    const score = r2(lineup.filter((p) => p.starter).reduce((a, p) => a + (p.points ?? 0), 0))
    return { ...s, name, abbrev, record, lineup, score }
  }
  return {
    ...v,
    leagueName: 'Gridiron Gurus',
    mine: side(v.mine, 'Stafford Infection', 'STAF', '9-3'),
    opponent: v.opponent && side(v.opponent, 'Maye Day', 'MAYE', '8-4'),
    others: [
      { left: { teamId: 1, name: 'Jeanty Bouquet', abbrev: 'JEAN', logo: null, record: '10-2', score: 102.86 }, right: { teamId: 2, name: 'Kupp of Joe', abbrev: 'KUPP', logo: null, record: '6-6', score: 88.14 } },
      { left: { teamId: 3, name: 'Bijan Mustard', abbrev: 'BIJ', logo: null, record: '7-5', score: 79.5 }, right: { teamId: 4, name: 'Puka Shells', abbrev: 'PUKA', logo: null, record: '5-7', score: 93.02 } },
      { left: { teamId: 7, name: 'Hurts Donut', abbrev: 'HURT', logo: null, record: '4-8', score: 61.3 }, right: { teamId: 8, name: 'Kittle Me This', abbrev: 'KIT', logo: null, record: '6-6', score: 74.66 } },
    ],
  }
}

const fb = readMatchup('football', football as unknown as WireLeague, 6)!
const nfl = playFootball(fb)
// The race: the afternoon so far, ending at the scores above.
const race = (() => {
  const mine = nfl.mine.score
  const theirs = nfl.opponent?.score ?? 0
  const marks: Array<[number, number, number]> = [
    [330, 0, 0], [300, 0.12, 0.2], [270, 0.24, 0.31], [240, 0.38, 0.36], [210, 0.47, 0.52], [180, 0.55, 0.61],
    [150, 0.62, 0.66], [120, 0.7, 0.68], [90, 0.78, 0.74], [60, 0.86, 0.85], [30, 0.94, 0.9], [2, 1, 1],
  ]
  return marks.map(([m, a, b]) => ({ ago: ago(m), mine: r2(mine * a), opponent: r2(theirs * b) }))
})()
write('nfl.json', { id: 'fl_espn_nfl', name: 'Gridiron Gurus', teamName: 'Stafford Infection', matchup: nfl, race })

// ---------------------------------------------------------------- Basketball (categories)

const TODAY = 85
type Line = [pts: number, blk: number, stl: number, ast: number, reb: number, to: number, fgm: number, fga: number, ftm: number, fta: number, tpm: number]
const stats = (l: Line) => ({ 0: l[0], 1: l[1], 2: l[2], 3: l[3], 6: l[4], 11: l[5], 13: l[6], 14: l[7], 15: l[8], 16: l[9], 17: l[10], 40: 34, 42: 1 })
/** The same line a few days on: a little up or down, so each day reads differently. */
const vary = (l: Line, day: number, seed: string): Line => {
  const f = 0.6 + unit(`${seed}${day}`) * 0.8
  const n = (v: number) => Math.max(0, Math.round(v * f))
  const fga = n(l[7])
  const fgm = Math.min(fga, n(l[6]))
  const fta = n(l[9])
  return [fgm * 2 + Math.min(fta, n(l[8])) + n(l[10]), n(l[1]), n(l[2]), n(l[3]), n(l[4]), n(l[5]), fgm, fga, Math.min(fta, n(l[8])), fta, Math.min(n(l[10]), fgm)]
}

interface Add {
  id: number
  name: string
  team: number
  pos: number
  slot: number
  /** Today's line; null: no game today. */
  line: Line | null
  injury?: string
}
// Slots: 0 PG, 1 SG, 2 SF, 3 PF, 4 C, 5 G, 6 F, 11 UTIL, 12 BE, 13 IR. Positions: 1 PG … 5 C.
const ADD: Record<number, Array<Add>> = {
  1: [
    { id: 3136193, name: 'Devin Booker', team: 21, pos: 2, slot: 1, line: [27, 0, 1, 7, 4, 3, 10, 21, 5, 5, 2] },
    { id: 4432573, name: 'Paolo Banchero', team: 19, pos: 4, slot: 3, line: [24, 1, 1, 5, 9, 4, 9, 19, 6, 8, 0] },
    { id: 3934672, name: 'Jalen Brunson', team: 18, pos: 1, slot: 5, line: [31, 0, 1, 6, 3, 2, 11, 22, 7, 8, 2] },
    { id: 4433134, name: 'Scottie Barnes', team: 28, pos: 3, slot: 6, line: null },
    { id: 4432158, name: 'Evan Mobley', team: 5, pos: 4, slot: 11, line: [17, 3, 1, 3, 11, 2, 7, 12, 3, 4, 0] },
    { id: 3078576, name: 'Derrick White', team: 2, pos: 2, slot: 11, line: [14, 1, 2, 4, 3, 1, 5, 11, 0, 0, 4], injury: 'DAY_TO_DAY' },
    { id: 4066261, name: 'Bam Adebayo', team: 14, pos: 5, slot: 12, line: [19, 1, 2, 4, 12, 3, 8, 14, 3, 4, 0] },
    { id: 4279888, name: 'Ja Morant', team: 29, pos: 1, slot: 13, line: null, injury: 'OUT' },
  ],
  2: [
    { id: 4594268, name: 'Anthony Edwards', team: 16, pos: 2, slot: 1, line: [33, 1, 2, 4, 6, 3, 12, 24, 4, 5, 5] },
    { id: 4065648, name: 'Jayson Tatum', team: 2, pos: 3, slot: 2, line: [26, 1, 1, 6, 10, 3, 9, 21, 5, 6, 3] },
    { id: 3032977, name: 'Giannis Antetokounmpo', team: 15, pos: 4, slot: 3, line: [35, 2, 1, 7, 13, 4, 14, 22, 7, 12, 0] },
    { id: 4431678, name: 'Tyrese Maxey', team: 20, pos: 1, slot: 5, line: null },
    { id: 4277961, name: 'Jaren Jackson Jr.', team: 29, pos: 4, slot: 6, line: [18, 3, 1, 1, 6, 2, 6, 14, 4, 5, 2] },
    { id: 3155942, name: 'Domantas Sabonis', team: 23, pos: 5, slot: 11, line: [15, 0, 1, 7, 14, 4, 6, 10, 3, 4, 0], injury: 'QUESTIONABLE' },
    { id: 4432166, name: 'Cade Cunningham', team: 8, pos: 1, slot: 11, line: [22, 0, 1, 9, 5, 5, 8, 19, 4, 4, 2] },
    { id: 4593803, name: 'Jalen Williams', team: 25, pos: 3, slot: 12, line: null },
  ],
}

function entry(a: Add, period: number, line: Line | null) {
  return {
    playerId: a.id,
    lineupSlotId: a.slot,
    playerPoolEntry: {
      player: {
        id: a.id,
        fullName: a.name,
        proTeamId: a.team,
        defaultPositionId: a.pos,
        injured: Boolean(a.injury),
        injuryStatus: a.injury ?? 'ACTIVE',
        stats: line ? [{ scoringPeriodId: period, statSourceId: 0, statSplitTypeId: 5, stats: stats(line) }] : [],
      },
    },
  }
}

/** The fixture with full rosters, its day `day` played (lines varied off today's). */
function basketballWire(day: number, scoring: 'H2H_CATEGORY' | 'H2H_POINTS' = 'H2H_CATEGORY'): WireLeague {
  const w = structuredClone(basketball) as any
  w.settings.name = 'Hardwood Heroes'
  w.settings.scoringSettings.scoringType = scoring
  w.scoringPeriodId = day
  for (const t of w.teams) {
    t.name = t.id === 1 ? 'Splash Bros Inc' : 'Luka at Me Now'
    t.abbrev = t.id === 1 ? 'SPLA' : 'LUKA'
  }
  for (const side of [w.schedule[0].home, w.schedule[0].away]) {
    const adds = ADD[side.teamId] ?? []
    const day0 = side.rosterForCurrentScoringPeriod.entries
    // Today's fixture lines, carried to the day asked for.
    for (const e of day0) {
      const s = e.playerPoolEntry.player.stats?.[0]
      if (s && day !== TODAY) {
        const l = s.stats
        const base: Line = [l[0], l[1], l[2], l[3], l[6], l[11], l[13], l[14], l[15], l[16], l[17]]
        s.stats = stats(day > TODAY ? base : vary(base, day, e.playerPoolEntry.player.fullName))
        if (day > TODAY) e.playerPoolEntry.player.stats = []
        else s.scoringPeriodId = day
      }
    }
    for (const a of adds) {
      const line = a.line && day < TODAY ? vary(a.line, day, a.name) : day === TODAY ? a.line : null
      day0.push(entry(a, day, line))
      // The matchup so far: about three games' worth.
      side.rosterForMatchupPeriod.entries.push(entry(a, 0, a.line ? (a.line.map((v) => v * 3) as Line) : null))
    }
  }
  return w
}

const proTeams = (v: MatchupView | null) => {
  if (!v) return v
  const fix = (l: Array<LineupPlayer> | null | undefined) =>
    l?.map((p) => ({ ...p, teamAbbrev: p.proTeamId ? (NBA[p.proTeamId] ?? null) : null }))
  for (const s of [v.mine, v.opponent]) {
    if (!s) continue
    s.lineup = fix(s.lineup)!
    if (s.summary) s.summary = fix(s.summary)
  }
  return v
}

const nba = proTeams(readMatchup('basketball', basketballWire(TODAY), 1, undefined))!
nba.leagueName = 'Hardwood Heroes'
nba.mine.record = '8-3-1'
nba.opponent!.record = '7-4-1'
nba.others = [
  { left: { teamId: 3, name: 'Wemby Wonders', abbrev: 'WEMB', logo: null, record: '9-3-0', score: 5 }, right: { teamId: 4, name: 'Brunson Burner', abbrev: 'BRUN', logo: null, record: '5-7-0', score: 3 }, ties: 1 },
  { left: { teamId: 5, name: 'Dame Time', abbrev: 'DAME', logo: null, record: '6-6-0', score: 4 }, right: { teamId: 6, name: 'Shai Hard', abbrev: 'SHAI', logo: null, record: '6-5-1', score: 4 }, ties: 1 },
]
const days: Record<string, unknown> = {}
for (const d of nba.days ?? []) {
  if (d === TODAY) continue
  const day = readMatchupDay('basketball', basketballWire(d), 1, d, nba.matchupPeriod)
  if (!day) continue
  const fix = (l: Array<LineupPlayer> | null) => l?.map((p) => ({ ...p, teamAbbrev: p.proTeamId ? (NBA[p.proTeamId] ?? null) : null })) ?? null
  days[d] = { ...day, mine: fix(day.mine), opponent: fix(day.opponent) }
}
write('nba.json', { id: 'fl_espn_nba', name: 'Hardwood Heroes', teamName: 'Splash Bros Inc', matchup: nba, days })

// ---------------------------------------------------------------- Basketball (points)

// ESPN's default points scoring for basketball.
const POINTS: Array<[statId: string, label: string, per: number]> = [
  ['0', 'PTS', 1], ['6', 'REB', 1], ['3', 'AST', 2], ['2', 'STL', 4], ['1', 'BLK', 4], ['11', 'TO', -2],
  ['13', 'FGM', 2], ['14', 'FGA', -1], ['15', 'FTM', 1], ['16', 'FTA', -1], ['17', '3PM', 1],
]
const pv = proTeams(readMatchup('basketball', basketballWire(TODAY, 'H2H_POINTS'), 1))!
// Today's raw stats, from the category read of the same day.
const raw = new Map([...nba.mine.lineup, ...(nba.opponent?.lineup ?? [])].map((p) => [p.espnId, p.dayStats]))
const score = (l: Array<LineupPlayer>) =>
  l.map((p) => {
    const s = raw.get(p.espnId)
    if (!s || !s['42']) return { ...p, dayLine: null, dayStats: null, projected: r1(28 + unit(p.name) * 22) }
    const breakdown = POINTS.filter(([id]) => s[id]).map(([id, label, per]) => ({ statId: Number(id), label, value: s[id], points: s[id] * per }))
    const points = breakdown.reduce((a, b) => a + b.points, 0)
    return { ...p, dayLine: null, dayStats: null, breakdown, points, projected: r1(points * (0.8 + unit(p.name) * 0.4)) }
  })
pv.mine.lineup = score(pv.mine.lineup)
pv.opponent!.lineup = score(pv.opponent!.lineup)
pv.leagueName = 'Hardwood Heroes Points'
// The week so far (earlier days) plus today's Starters.
const today = (l: Array<LineupPlayer>) => l.filter((p) => p.starter).reduce((a, p) => a + (p.points ?? 0), 0)
pv.mine.score = r1(612.5 + today(pv.mine.lineup))
pv.opponent!.score = r1(598 + today(pv.opponent!.lineup))
pv.mine.projected = r1(pv.mine.score + 296.4)
pv.opponent!.projected = r1(pv.opponent!.score + 301.8)
pv.mine.record = '8-3'
pv.opponent!.record = '7-4'
write('nba-points.json', { id: 'fl_espn_nba_points', name: 'Hardwood Heroes Points', teamName: 'Splash Bros Inc', matchup: pv })
