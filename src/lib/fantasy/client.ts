/**
 * ESPN Fantasy reads (docs/adr/0004), always with the Viewer's own session
 * cookies and never cached across Viewers, and the roster moves a Viewer
 * confirms (docs/adr/0010). Server only. ESPN rejects requests without a
 * browser User-Agent, which Workers don't send.
 */

import { SPORTS } from './sports'
import { ACTIVITY_LIMIT, ESPN_ACTIVITY_TYPES } from './activity'
import { statIds } from './freeAgents'
import type { FantasySport } from './sports'
import type { WireTopic, WireWaiver } from './activity'
import type { WireLeague } from './matchup'
import type { WireAvailable } from './freeAgents'
import type { WireLineupChange } from './lineup'
import type { WireMove } from './moves'
import type { WireProSchedule } from './proSchedule'
import type { FetchOptions } from '@/lib/sources/pool'
import {
  BROWSER_USER_AGENT,
  fetchWithRetry,
  withDeadline,
} from '@/lib/sources/pool'

export interface EspnSession {
  swid: string
  espnS2: string
}

export class EspnError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message)
  }
}

/** SWID as ESPN expects it: an upper-case GUID in braces. */
export function bracedSwid(swid: string): string {
  return `{${swid.trim().replace(/[{}]/g, '').toUpperCase()}}`
}

async function get<T>(
  url: string,
  session: EspnSession | null,
  /** ESPN's x-fantasy-filter: which of a view's records to send. */
  filter?: unknown,
  options?: FetchOptions,
): Promise<T> {
  const headers: Record<string, string> = {
    accept: 'application/json',
    'user-agent': BROWSER_USER_AGENT,
  }
  if (filter !== undefined) headers['x-fantasy-filter'] = JSON.stringify(filter)
  if (session) {
    headers.cookie = `espn_s2=${session.espnS2}; SWID=${bracedSwid(session.swid)}`
  }
  const res = await fetchWithRetry(url, { headers }, undefined, options)
  if (!res.ok) {
    throw new EspnError(res.status, `ESPN ${res.status}`)
  }
  return (await res.json()) as T
}

/**
 * The Viewer's fan profile, which lists their Fantasy leagues; null when
 * ESPN has no profile under their SWID ("fan not found"). ESPN's own site
 * asks with the braced SWID, so that's tried first, then the bare GUID.
 */
export async function fanProfile(session: EspnSession): Promise<unknown> {
  const braced = bracedSwid(session.swid)
  for (const id of [encodeURIComponent(braced), braced.replace(/[{}]/g, '')]) {
    try {
      return await get(
        `https://fan.api.espn.com/apis/v2/fans/${id}?displayEvents=true&displayNow=true&context=fantasy&source=espn&lang=en&region=us`,
        session,
      )
    } catch (error) {
      if (!(error instanceof EspnError && error.status === 404)) throw error
    }
  }
  return null
}

function leagueUrl(
  sport: FantasySport,
  season: number,
  leagueId: string,
): string {
  return `https://lm-api-reads.fantasy.espn.com/apis/v3/games/${SPORTS[sport].code}/seasons/${season}/segments/0/leagues/${encodeURIComponent(leagueId)}`
}

/** A league's recent adds, drops and trades, newest first. */
export async function leagueActivity(
  session: EspnSession | null,
  sport: FantasySport,
  season: number,
  leagueId: string,
): Promise<Array<WireTopic>> {
  const res = await get<{ topics?: Array<WireTopic> }>(
    `${leagueUrl(sport, season, leagueId)}/communication/?view=kona_league_communication`,
    session,
    {
      topics: {
        filterType: { value: ['ACTIVITY_TRANSACTIONS'] },
        limit: ACTIVITY_LIMIT,
        limitPerMessageSet: { value: ACTIVITY_LIMIT },
        offset: 0,
        sortMessageDate: { sortPriority: 1, sortAsc: false },
        filterIncludeMessageTypeIds: { value: ESPN_ACTIVITY_TYPES },
      },
    },
  )
  return res.topics ?? []
}

/**
 * A league's waiver claims, losing ones too. ESPN has served them at two
 * paths; an empty list when neither does.
 */
export async function waiverClaims(
  session: EspnSession | null,
  sport: FantasySport,
  season: number,
  leagueId: string,
): Promise<Array<WireWaiver>> {
  const base = leagueUrl(sport, season, leagueId)
  const filter = { transactions: { filterType: { value: ['WAIVER'] } } }
  for (const url of [
    `${base}/transactions/?view=mTransactions2`,
    `${base}?view=mTransactions2`,
  ]) {
    const res = await get<{ transactions?: Array<WireWaiver> }>(
      url,
      session,
      filter,
    ).catch(() => null)
    if (res?.transactions?.length) return res.transactions
  }
  return []
}

/**
 * The league's most rostered Players at every slot, to name those a
 * lookup by id didn't: ESPN honours this where it may not `filterIds`.
 */
export async function playerPool(
  session: EspnSession | null,
  sport: FantasySport,
  season: number,
  leagueId: string,
): Promise<Array<PlayerCard>> {
  const res = await get<{
    players?: Array<{
      id?: number
      player?: Omit<PlayerCard, 'id'> & { id?: number }
    }>
  }>(`${leagueUrl(sport, season, leagueId)}?view=kona_player_info`, session, {
    players: {
      filterSlotIds: { value: Array.from({ length: 26 }, (_, i) => i) },
      sortPercOwned: { sortPriority: 1, sortAsc: false },
      limit: 2000,
      offset: 0,
    },
  })
  return cardsOf(res.players)
}

/**
 * The league's free agents and waiver Players, or those on its teams, most
 * rostered first: the first `limit` of them.
 */
export async function availablePlayers(
  session: EspnSession | null,
  sport: FantasySport,
  season: number,
  leagueId: string,
  limit: number,
  status: ReadonlyArray<string> = ['FREEAGENT', 'WAIVERS'],
): Promise<Array<WireAvailable>> {
  const res = await get<{ players?: Array<WireAvailable> }>(
    `${leagueUrl(sport, season, leagueId)}?view=kona_player_info`,
    session,
    {
      players: {
        filterStatus: { value: status },
        filterSlotIds: { value: Array.from({ length: 26 }, (_, i) => i) },
        sortPercOwned: { sortPriority: 1, sortAsc: false },
        // Each Player's lines this season and lately, not every period's.
        filterStatsForTopScoringPeriodIds: {
          value: 2,
          additionalValue: statIds(season),
        },
        limit,
        offset: 0,
      },
    },
  )
  return res.players ?? []
}

/**
 * A few of the league's Players, on a team or not, with tonight's line in
 * the league's own points, their season's and last 15 days', and in
 * football their projection for `period`; and the league's scoring period
 * now.
 */
export async function playersNow(
  session: EspnSession | null,
  sport: FantasySport,
  season: number,
  leagueId: string,
  ids: ReadonlyArray<number>,
  period: number | null,
): Promise<{ players: Array<WireAvailable>; period: number | null }> {
  const res = await get<{
    players?: Array<WireAvailable>
    scoringPeriodId?: number
  }>(`${leagueUrl(sport, season, leagueId)}?view=kona_player_info`, session, {
    players: {
      filterIds: { value: ids },
      // ESPN answers 400 without a place, an order and a limit.
      filterSlotIds: { value: Array.from({ length: 26 }, (_, i) => i) },
      sortPercOwned: { sortPriority: 1, sortAsc: false },
      filterStatsForTopScoringPeriodIds: {
        value: 2,
        additionalValue: [
          ...statIds(season),
          ...(sport === 'football' && period !== null
            ? [`11${season}${period}`]
            : []),
        ],
      },
      limit: ids.length,
      offset: 0,
    },
  })
  return {
    players: res.players ?? [],
    period: res.scoringPeriodId ?? null,
  }
}

/** The pro schedule changes rarely: read it once an hour per sport. */
const SCHEDULE_TTL_MS = 60 * 60_000
const schedules = new Map<string, { at: number; wire: WireProSchedule }>()

/**
 * Every pro Team's Games this season (public: no session), kept in this
 * isolate for an hour since it's the same for every Viewer.
 */
export async function proSchedule(
  sport: FantasySport,
  season: number,
  now: number = Date.now(),
  options?: FetchOptions,
): Promise<WireProSchedule> {
  const key = `${sport}:${season}`
  const kept = schedules.get(key)
  if (kept && now - kept.at < SCHEDULE_TTL_MS) return kept.wire
  const wire = await get<WireProSchedule>(
    `https://lm-api-reads.fantasy.espn.com/apis/v3/games/${SPORTS[sport].code}/seasons/${season}?view=proTeamSchedules_wl`,
    null,
    undefined,
    options,
  )
  schedules.set(key, { at: now, wire })
  return wire
}

/** How long a Lineup waits for the schedule, and leaves one that failed. */
const QUICK_SCHEDULE_MS = 1_000
const SCHEDULE_DOWN_MS = 60_000
const downUntil = new Map<string, number>()

/**
 * The pro schedule where it's only for show: one short try, then the last
 * one this isolate read, however old, or null. Never rejects.
 */
export async function quickSchedule(
  sport: FantasySport,
  season: number,
  now: number = Date.now(),
): Promise<WireProSchedule | null> {
  const key = `${sport}:${season}`
  const last = () => schedules.get(key)?.wire ?? null
  if (now < (downUntil.get(key) ?? 0)) return last()
  try {
    return await proSchedule(sport, season, now, {
      attempts: 1,
      timeoutMs: QUICK_SCHEDULE_MS,
    })
  } catch {
    downUntil.set(key, now + SCHEDULE_DOWN_MS)
    return last()
  }
}

export interface PlayerCard {
  id: number
  fullName?: string
  proTeamId?: number
  defaultPositionId?: number
}

function cardsOf(
  players:
    | Array<{ id?: number; player?: Omit<PlayerCard, 'id'> & { id?: number } }>
    | undefined,
): Array<PlayerCard> {
  return (players ?? []).flatMap((e) => {
    const id = e.player?.id ?? e.id
    return id === undefined ? [] : [{ ...e.player, id }]
  })
}

/** Who some Players are (name, pro team, position), by ESPN id. */
export async function playerCards(
  session: EspnSession | null,
  sport: FantasySport,
  season: number,
  leagueId: string,
  ids: ReadonlyArray<number>,
): Promise<Array<PlayerCard>> {
  if (ids.length === 0) return []
  const res = await get<{
    players?: Array<{
      id?: number
      player?: Omit<PlayerCard, 'id'> & { id?: number }
    }>
  }>(`${leagueUrl(sport, season, leagueId)}?view=kona_playercard`, session, {
    players: { filterIds: { value: ids }, limit: ids.length },
  })
  return cardsOf(res.players)
}

/**
 * A league's teams, Lineups, this period's Matchups and settings; with a
 * scoring period, the Lineups and stat lines are that day's.
 */
export function leagueViews(
  session: EspnSession | null,
  sport: FantasySport,
  season: number,
  leagueId: string,
  scoringPeriod?: number,
): Promise<WireLeague> {
  const views = ['mTeam', 'mRoster', 'mMatchup', 'mMatchupScore', 'mSettings']
  const query = [
    ...views.map((v) => `view=${v}`),
    ...(scoringPeriod === undefined
      ? []
      : [`scoringPeriodId=${scoringPeriod}`]),
  ].join('&')
  return get(`${leagueUrl(sport, season, leagueId)}?${query}`, session)
}

/**
 * One season of a league for its History (fantasy/history.ts): its
 * teams and managers, every matchup's result with its playoff tier
 * (mMatchupScore carries it; mMatchup doesn't), its settings and the
 * seasons before it. ESPN keeps seasons before 2018 at leagueHistory,
 * answered as a one-league array; each address is tried if the other
 * refuses.
 */
export async function seasonLeague(
  session: EspnSession | null,
  sport: FantasySport,
  season: number,
  leagueId: string,
): Promise<WireLeague> {
  const views = 'view=mTeam&view=mMatchupScore&view=mSettings'
  const current = `${leagueUrl(sport, season, leagueId)}?${views}`
  const older = `https://lm-api-reads.fantasy.espn.com/apis/v3/games/${SPORTS[sport].code}/leagueHistory/${encodeURIComponent(leagueId)}?seasonId=${season}&${views}`
  const [first, second] =
    season < HISTORY_ADDRESS_FROM ? [older, current] : [current, older]
  const one = (res: WireLeague | Array<WireLeague>) =>
    (Array.isArray(res) ? res[0] : res) ?? {}
  try {
    return one(await get<WireLeague | Array<WireLeague>>(first, session))
  } catch (error) {
    if (!(error instanceof EspnError && [401, 404].includes(error.status))) {
      throw error
    }
    return one(await get<WireLeague | Array<WireLeague>>(second, session))
  }
}

/** The first season ESPN serves at its current league address. */
export const HISTORY_ADDRESS_FROM = 2018

/**
 * A league's teams, rosters and settings (waiver budgets) as they are now,
 * or in a scoring period: the check before a move, lighter than the whole
 * of leagueViews.
 */
export function leagueRosters(
  session: EspnSession | null,
  sport: FantasySport,
  season: number,
  leagueId: string,
  scoringPeriod?: number,
): Promise<WireLeague> {
  const period =
    scoringPeriod === undefined ? '' : `&scoringPeriodId=${scoringPeriod}`
  return get(
    `${leagueUrl(sport, season, leagueId)}?view=mTeam&view=mRoster&view=mSettings&view=mStatus${period}`,
    session,
  )
}

/**
 * One team's roster in a scoring period (or now), with the league's owners,
 * settings and status: a Lineup to set. Every team's roster without a team.
 */
export function leagueLineup(
  session: EspnSession,
  sport: FantasySport,
  season: number,
  leagueId: string,
  teamId: number | null,
  scoringPeriod?: number,
): Promise<WireLeague> {
  const query = [
    'view=mTeam&view=mRoster&view=mSettings&view=mStatus',
    ...(teamId === null ? [] : [`rosterForTeamId=${teamId}`]),
    ...(scoringPeriod === undefined
      ? []
      : [`scoringPeriodId=${scoringPeriod}`]),
  ].join('&')
  return get(`${leagueUrl(sport, season, leagueId)}?${query}`, session)
}

/** How long a move waits for ESPN before it's recorded as unknown. */
const MOVE_TIMEOUT_MS = 20_000

/**
 * Send a roster move or lineup change to ESPN, once: never retried, since a lost answer
 * might mean it went through. A status of null means none came back.
 */
export async function postMove(
  session: EspnSession,
  sport: FantasySport,
  season: number,
  leagueId: string,
  move: WireMove | WireLineupChange,
): Promise<{ status: number | null; body: unknown }> {
  const url = `https://lm-api-writes.fantasy.espn.com/apis/v3/games/${SPORTS[sport].code}/seasons/${season}/segments/0/leagues/${encodeURIComponent(leagueId)}/transactions/`
  try {
    return await withDeadline(MOVE_TIMEOUT_MS, async (signal) => {
      const res = await fetch(url, {
        method: 'POST',
        headers: {
          accept: 'application/json',
          'content-type': 'application/json',
          'user-agent': BROWSER_USER_AGENT,
          origin: 'https://fantasy.espn.com',
          referer: 'https://fantasy.espn.com/',
          cookie: `espn_s2=${session.espnS2}; SWID=${bracedSwid(session.swid)}`,
        },
        body: JSON.stringify(move),
        signal,
      })
      const body: unknown = await res.json().catch(() => null)
      return { status: res.status, body }
    })
  } catch {
    return { status: null, body: null }
  }
}
