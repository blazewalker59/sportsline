/**
 * Matching Kalshi's games, teams and players to ours. Kalshi's
 * abbreviations differ from our Sources' (WAS vs WSH), so Teams match on
 * names: Kalshi's location ("Washington") or nickname (from "WAS
 * Commanders"). Pure.
 */

import type { League } from '@/lib/model/types'
import { normalizeTeamName } from '@/lib/brand/teamColors'

const LEAGUES: Record<string, League> = {
  NFL: 'nfl',
  NCAAFB: 'cfb',
  NCAAF: 'cfb',
  CFB: 'cfb',
  NCAAMB: 'cbb',
  NCAAB: 'cbb',
  NBA: 'nba',
  MLB: 'mlb',
  NHL: 'nhl',
}

/** Our League for Kalshi's league name, if we cover it. */
export function leagueOf(kalshiLeague: string | undefined): League | null {
  return (kalshiLeague && LEAGUES[kalshiLeague.toUpperCase()]) || null
}

/** A Kalshi team's names as one key: "Washington|WAS Commanders". */
export function kalshiTeamKey(name?: string, teamName?: string): string {
  return [name ?? '', teamName ?? ''].join('|')
}

/**
 * Does our Team's name fit Kalshi's? Any of Kalshi's location ("Miami
 * (FL)" read as "Miami"), nickname whole ("White Sox", where the location
 * is "Chicago WS") or after an abbreviation ("WAS Commanders" read as
 * "Commanders"), or mascot alone. Loose on purpose: a Game also has to
 * match on League, day and the other team.
 */
export function teamMatches(kalshiKey: string, ourName: string): boolean {
  const ours = ` ${normalizeTeamName(ourName)} `
  const [location = '', teamName = ''] = kalshiKey.split('|')
  const plain = (s: string) => s.replace(/\([^)]*\)/g, ' ')
  const words = plain(teamName).trim().split(/\s+/)
  const candidates = [
    location,
    plain(location),
    plain(teamName),
    words.slice(1).join(' '),
    words.at(-1) ?? '',
  ]
  return candidates.some((n) => {
    const norm = normalizeTeamName(n)
    return norm.length >= 4 && ours.includes(` ${norm} `)
  })
}

export interface GameCandidate {
  id: string
  startsAt: string
  homeName: string
  awayName: string
}

/** The stored Game with both Kalshi teams, nearest the expected start. */
export function findGame(
  candidates: ReadonlyArray<GameCandidate>,
  kalshi: { homeKey: string; awayKey: string; startsAt: string | null },
): string | null {
  const target = kalshi.startsAt ? Date.parse(kalshi.startsAt) : NaN
  const fits = candidates.filter(
    (g) =>
      (teamMatches(kalshi.homeKey, g.homeName) &&
        teamMatches(kalshi.awayKey, g.awayName)) ||
      // Neutral sites and listing quirks: either way round.
      (teamMatches(kalshi.homeKey, g.awayName) &&
        teamMatches(kalshi.awayKey, g.homeName)),
  )
  if (fits.length === 0) return null
  if (Number.isNaN(target)) return fits[0].id
  return fits.reduce((best, g) =>
    Math.abs(Date.parse(g.startsAt) - target) <
    Math.abs(Date.parse(best.startsAt) - target)
      ? g
      : best,
  ).id
}

/**
 * The team code a player market's ticker leads with: "MIN" from
 * KXNFLRECYDS-26DEC10MINNE-MINJJEFFERSON18-80. The event's codes
 * ("MINNE", away then home) are split every way that leaves two codes of
 * two or more letters; the player's part starts with one of them, and
 * the longest that fits is the code ("MIN", not "MI"; "LAC", not "LA").
 * Null when none fits (or it isn't a player market).
 */
export function tickerTeamCode(
  eventTicker: string,
  marketTicker: string,
): string | null {
  const codes = eventTicker.split('-')[1]?.replace(/^\d{2}[A-Z]{3}\d{2}/, '')
  const subject = marketTicker.split('-')[2]
  if (!codes || !subject) return null
  let best: string | null = null
  for (let i = 2; i <= codes.length - 2; i++) {
    for (const c of [codes.slice(0, i), codes.slice(i)]) {
      if (subject.startsWith(c) && c.length > (best?.length ?? 0)) best = c
    }
  }
  return best
}

/**
 * Which of a Game's teams a ticker's code is: by abbreviation ("MIN"), or
 * failing that (Kalshi's WAS is ESPN's WSH) by the other team's. Null when
 * neither settles it.
 */
export function teamOfCode(
  code: string | null,
  eventTicker: string,
  game: ReadonlyArray<{ id: string; abbreviation: string }>,
): string | null {
  if (!code || game.length !== 2) return null
  const same = (a: string, b: string) => a.toUpperCase() === b.toUpperCase()
  const exact = game.filter((t) => same(t.abbreviation, code))
  if (exact.length === 1) return exact[0].id
  if (exact.length > 1) return null
  // The event's other code is the other team's.
  const codes = eventTicker.split('-')[1]?.replace(/^\d{2}[A-Z]{3}\d{2}/, '')
  const other = codes?.startsWith(code)
    ? codes.slice(code.length)
    : codes?.endsWith(code)
      ? codes.slice(0, -code.length)
      : null
  if (!other) return null
  const others = game.filter((t) => same(t.abbreviation, other))
  return others.length === 1
    ? (game.find((t) => t.id !== others[0].id)?.id ?? null)
    : null
}

export interface PlayerCandidate {
  id: string
  name: string
  teamId: string | null
}

/**
 * The one Player a name means: the only one with it, else the only one
 * with it on the Leg's team, else the only one on either of its Game's
 * teams. Null when the name stays shared: a wrong Player is worse than
 * none.
 */
export function pickPlayer(
  candidates: ReadonlyArray<PlayerCandidate>,
  name: string,
  teams: { team: string | null; game: ReadonlyArray<string> },
): string | null {
  const want = normalizePlayerName(name)
  const named = candidates.filter((p) => normalizePlayerName(p.name) === want)
  if (named.length <= 1) return named[0]?.id ?? null
  const only = (keep: (p: PlayerCandidate) => boolean) => {
    const hits = named.filter(keep)
    return hits.length === 1 ? hits[0].id : null
  }
  return (
    (teams.team ? only((p) => p.teamId === teams.team) : null) ??
    (teams.game.length > 0
      ? only((p) => p.teamId !== null && teams.game.includes(p.teamId))
      : null)
  )
}

/** A person's name for comparison: no accents, punctuation or suffixes. */
export function normalizePlayerName(name: string): string {
  return normalizeTeamName(name)
    .replace(/\b(jr|sr|ii|iii|iv|v)\b/g, '')
    .replace(/\s+/g, ' ')
    .trim()
}
