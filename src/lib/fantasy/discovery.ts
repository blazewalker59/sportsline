/**
 * The Viewer's Fantasy leagues from ESPN's fan profile
 * (fan.api.espn.com/apis/v2/fans/{SWID}). Its shape isn't documented and
 * has moved over the years, so both known forms are read: preference
 * entries (`metaData.entry` with `groups[].groupId` and a game id), and
 * flat league rows. Pure.
 */

import { sportOfCode } from './sports'
import type { FantasySport } from './sports'

export interface DiscoveredLeague {
  sport: FantasySport
  leagueId: string
  season: number | null
  teamId: number | null
  name: string
  teamName: string | null
}

/** ESPN's fantasy game ids. */
const GAME_IDS: Record<number, FantasySport> = {
  1: 'football',
  2: 'baseball',
  3: 'basketball',
}

type Row = Record<string, unknown>

/**
 * What a look for leagues found, as it's kept: counts, and never an id, a
 * name or anything else of theirs. `none`: ESPN has no fan profile under
 * that SWID, so nothing is known. `unread`: ESPN didn't say.
 */
export interface EspnFound {
  profile: 'read' | 'none' | 'unread'
  /** Preferences listed, and the leagues known among them. */
  listed: number
  known: number
  /** The rest, by why each was left out. */
  dropped: Partial<Record<Dropped, number>>
}
type Dropped = 'other' | 'game' | 'league' | 'shape'

const isRow = (v: unknown): v is Row => typeof v === 'object' && v !== null
const num = (v: unknown) =>
  typeof v === 'number' ? v : typeof v === 'string' && v ? Number(v) : null
const str = (v: unknown) =>
  typeof v === 'string' && v ? v : typeof v === 'number' ? String(v) : null

/** `abbrev` is the game's ("FFL") in what ESPN sends now. */
function sportOf(entry: Row): FantasySport | null {
  const gameId = num(entry.gameId)
  const known = gameId !== null ? GAME_IDS[gameId] : undefined
  if (known) return known
  const code = [entry.gameAbbrev, entry.abbrevGame, entry.abbrev]
    .map((v) => sportOfCode((str(v) ?? '').toLowerCase()))
    .find((s) => s !== null)
  return code ?? null
}

function fromEntry(entry: Row): DiscoveredLeague | null {
  const groups = Array.isArray(entry.groups) ? entry.groups.filter(isRow) : []
  const group = groups.find((g) => str(g.groupId) !== null)
  const leagueId = str(group?.groupId) ?? str(entry.leagueId)
  const sport = sportOf(entry)
  if (!leagueId || !sport) return null
  const teamName = [str(entry.entryLocation), str(entry.entryNickname)]
    .filter(Boolean)
    .join(' ')
  return {
    sport,
    leagueId,
    season: num(entry.seasonId),
    teamId: num(entry.entryId),
    name: str(group?.groupName) ?? `League ${leagueId}`,
    teamName: teamName || null,
  }
}

function fromFlat(row: Row, sport: FantasySport): DiscoveredLeague | null {
  const leagueId = str(row.leagueId) ?? str(row.league_id)
  if (!leagueId) return null
  return {
    sport,
    leagueId,
    season: num(row.seasonId),
    teamId: num(row.teamId),
    name: str(row.leagueName) ?? str(row.name) ?? `League ${leagueId}`,
    teamName: str(row.teamName),
  }
}

const FLAT_KEYS: Record<string, FantasySport> = {
  fantasyFootball: 'football',
  fantasyBasketball: 'basketball',
  fantasyBaseball: 'baseball',
}

export const discoverLeagues = (profile: unknown): Array<DiscoveredLeague> =>
  readProfile(profile).leagues

/** The leagues in a fan profile (null: there is none), and what was seen. */
export function readProfile(profile: unknown): {
  leagues: Array<DiscoveredLeague>
  found: EspnFound
} {
  const dropped: EspnFound['dropped'] = {}
  const drop = (why: Dropped) => (dropped[why] = (dropped[why] ?? 0) + 1)
  let listed = 0
  const found: Array<DiscoveredLeague> = []
  const add = (l: DiscoveredLeague | null) => {
    if (!l) return
    const same = found.find(
      (f) => f.sport === l.sport && f.leagueId === l.leagueId,
    )
    if (!same) found.push(l)
    else {
      same.teamId ??= l.teamId
      same.teamName ??= l.teamName
    }
  }
  const done = (read: EspnFound['profile']) => ({
    leagues: found,
    found: { profile: read, listed, known: found.length, dropped },
  })
  if (profile === null || profile === undefined) return done('none')
  if (!isRow(profile)) {
    drop('shape')
    return done('read')
  }
  const prefs = profile.preferences
  // Form 1: preference entries.
  if (Array.isArray(prefs)) {
    for (const p of prefs.filter(isRow)) {
      listed++
      const meta = isRow(p.metaData) ? p.metaData : null
      // A favourite team or a show they follow: not a Fantasy entry.
      if (!meta || !isRow(meta.entry)) drop('other')
      else if (!sportOf(meta.entry)) drop('game')
      else {
        const league = fromEntry(meta.entry)
        if (league) add(league)
        else drop('league')
      }
    }
  }
  // Form 2: flat rows grouped by sport.
  if (isRow(prefs)) {
    for (const [key, sport] of Object.entries(FLAT_KEYS)) {
      const rows = prefs[key]
      if (Array.isArray(rows))
        for (const r of rows.filter(isRow)) {
          listed++
          const league = fromFlat(r, sport)
          if (league) add(league)
          else drop('league')
        }
    }
  }
  return done('read')
}

/**
 * The league in an ESPN address, or in a message with one in it: a page's
 * ("…/football/team?leagueId=1&teamId=3") or the invitation ESPN's app
 * shares ("…/football/league/join?leagueId=1&inviteId=…"). A page's team
 * is whoever's copied it, so it isn't taken for the Viewer's.
 */
export function leagueFromUrl(
  input: string,
): { sport: FantasySport; leagueId: string } | null {
  const sport =
    /\b(?:fantasy\.espn\.com|espn\.com\/fantasy)\/(football|basketball|baseball)\//i
      .exec(input)?.[1]
      .toLowerCase() as FantasySport | undefined
  const leagueId = /[?&]leagueId=(\d+)/i.exec(input)?.[1]
  return sport && leagueId ? { sport, leagueId } : null
}
