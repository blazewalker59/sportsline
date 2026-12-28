/**
 * What's known before a Game starts (CONTEXT.md, "Game Preview"), from
 * ESPN's game summary. Every League reads it here, whatever its Source:
 * the NHL's and MLB's own APIs have no such page, so their Games are found
 * on ESPN's scoreboard by their Teams.
 */

import { getJson as jsonFrom } from '../pool'
import { espnHeadshot } from './common'
import type { EspnCompetitor, EspnScoreboard } from './common'
import type { League } from '@/lib/model/types'

const PATHS: Record<League, string> = {
  nba: 'basketball/nba',
  nfl: 'football/nfl',
  nhl: 'hockey/nhl',
  mlb: 'baseball/mlb',
  cfb: 'football/college-football',
  cbb: 'basketball/mens-college-basketball',
}
/** Leagues whose Source is ESPN: its ids are ours to look up. */
const ESPN_IDS: ReadonlySet<League> = new Set(['nba', 'nfl', 'cfb', 'cbb'])

const LEADERS = 3
const INJURIES = 6
const CHANNELS = 3

export interface PreviewLeader {
  /** The Player's id at the League's Source, when that's ESPN. */
  sourceId: string | null
  name: string
  headshotUrl: string | null
  value: string
}

export interface PreviewSide {
  /** "24–9–7" */
  record: string | null
  /** Their record at home, or on the road, as they'll play this one. */
  venueRecord: string | null
  /** Their last five, oldest first. */
  form: Array<{
    result: 'W' | 'L' | 'T'
    /** "vs TB 31–21" */
    text: string
  }>
  injuries: Array<{ name: string; position: string | null; status: string }>
}

export interface SourcePreview {
  /** "Ford Field, Detroit" */
  venue: string | null
  channels: Array<string>
  /** "DET −6" */
  line: string | null
  overUnder: number | null
  /** The home side's chance to win (0–1). */
  homeChance: number | null
  /** "MIN leads series 1–0" */
  series: string | null
  away: PreviewSide
  home: PreviewSide
  leaders: Array<{
    label: string
    away: PreviewLeader | null
    home: PreviewLeader | null
  }>
}

interface EspnTeamRefLike {
  id?: string
}
interface EspnLeaderCategory {
  name?: string
  displayName?: string
  leaders?: Array<{
    displayValue?: string
    mainStat?: { value?: string }
    athlete?: {
      id?: string
      displayName?: string
      headshot?: { href?: string }
    }
  }>
}

/** The parts of ESPN's `/summary?event=` read here: any may be missing. */
export interface EspnPreviewSummary {
  header?: {
    competitions?: Array<{
      competitors?: Array<
        EspnCompetitor & { record?: Array<{ type?: string; summary?: string }> }
      >
      broadcasts?: Array<{
        type?: { shortName?: string }
        market?: { type?: string }
        media?: { shortName?: string }
      }>
    }>
  }
  gameInfo?: { venue?: { fullName?: string; address?: { city?: string } } }
  pickcenter?: Array<{
    details?: string
    overUnder?: number
    awayTeamOdds?: { moneyLine?: number }
    homeTeamOdds?: { moneyLine?: number }
  }>
  predictor?: {
    homeTeam?: { gameProjection?: string }
    awayTeam?: { gameProjection?: string }
  }
  lastFiveGames?: Array<{
    team?: EspnTeamRefLike
    events?: Array<{
      atVs?: string
      gameDate?: string
      score?: string
      gameResult?: string
      opponent?: { abbreviation?: string }
    }>
  }>
  seasonseries?: Array<{ type?: string; summary?: string }>
  leaders?: Array<{
    team?: EspnTeamRefLike
    leaders?: Array<EspnLeaderCategory>
  }>
  injuries?: Array<{
    team?: EspnTeamRefLike
    injuries?: Array<{
      status?: string
      athlete?: {
        displayName?: string
        position?: { abbreviation?: string }
      }
    }>
  }>
}

/** Scores and records with a dash between them, and a real minus. */
const dashed = (s: string) => s.replace(/(\d)-(?=\d)/g, '$1–')
const minus = (s: string) => s.replace(/(^|\s)-(?=[\d.])/g, '$1−')

/** The chance a moneyline gives, the book's cut still in it. */
function impliedChance(line: number | undefined): number | null {
  if (!line || !Number.isFinite(line)) return null
  return line > 0 ? 100 / (line + 100) : -line / (-line + 100)
}

function homeChanceOf(s: EspnPreviewSummary): number | null {
  // ESPN's own projection; else (the NHL has none) the moneylines, with the
  // book's cut taken out.
  const projected = [s.predictor?.homeTeam, s.predictor?.awayTeam].map((t) =>
    Number(t?.gameProjection ?? NaN),
  )
  const odds = s.pickcenter?.[0]
  const [h, a] = projected.every((n) => Number.isFinite(n) && n >= 0)
    ? projected
    : [
        impliedChance(odds?.homeTeamOdds?.moneyLine),
        impliedChance(odds?.awayTeamOdds?.moneyLine),
      ]
  if (h === null || a === null || h + a <= 0) return null
  return h / (h + a)
}

function channelsOf(s: EspnPreviewSummary): Array<string> {
  const all = (s.header?.competitions?.[0]?.broadcasts ?? []).filter(
    (b) => b.media?.shortName && b.type?.shortName !== 'Radio',
  )
  const national = all.filter((b) => b.market?.type === 'National')
  const names = (national.length > 0 ? national : all).map(
    (b) => b.media!.shortName!,
  )
  return [...new Set(names)].slice(0, CHANNELS)
}

/** ESPN's summary as a preview; null when it isn't about two Teams. */
export function parsePreview(
  league: League,
  s: EspnPreviewSummary,
): SourcePreview | null {
  const competitors = s.header?.competitions?.[0]?.competitors ?? []
  const away = competitors.find((c) => c.homeAway === 'away')
  const home = competitors.find((c) => c.homeAway === 'home')
  if (!away || !home) return null
  const of = <T extends { team?: EspnTeamRefLike }>(
    list: ReadonlyArray<T> | undefined,
    c: { team: { id: string } },
  ) => list?.find((x) => x.team?.id === c.team.id)

  const side = (c: typeof away): PreviewSide => {
    const record = (...types: Array<string>) => {
      const r = c.record?.find((x) => x.type && types.includes(x.type))
      return r?.summary ? dashed(r.summary) : null
    }
    return {
      record: record('total'),
      venueRecord: c.homeAway === 'home' ? record('home') : record('road'),
      form: [...(of(s.lastFiveGames, c)?.events ?? [])]
        .sort((x, y) => (x.gameDate ?? '').localeCompare(y.gameDate ?? ''))
        .slice(-5)
        .flatMap((e) =>
          e.gameResult === 'W' || e.gameResult === 'L' || e.gameResult === 'T'
            ? [
                {
                  result: e.gameResult,
                  text: [
                    e.atVs,
                    e.opponent?.abbreviation,
                    e.score && dashed(e.score),
                  ]
                    .filter(Boolean)
                    .join(' '),
                },
              ]
            : [],
        ),
      // Who's in doubt for this one: someone on injured reserve isn't.
      injuries: (of(s.injuries, c)?.injuries ?? [])
        .flatMap((i) =>
          i.athlete?.displayName &&
          i.status &&
          !/reserve|active/i.test(i.status)
            ? [
                {
                  name: i.athlete.displayName,
                  position: i.athlete.position?.abbreviation ?? null,
                  status: i.status === 'Day-To-Day' ? 'Day to day' : i.status,
                },
              ]
            : [],
        )
        .slice(0, INJURIES),
    }
  }

  const leader = (
    c: typeof away,
    name: string | undefined,
  ): PreviewLeader | null => {
    const l = of(s.leaders, c)?.leaders?.find((x) => x.name === name)
      ?.leaders?.[0]
    const value = l?.mainStat?.value ?? l?.displayValue
    if (!l?.athlete?.displayName || !value) return null
    return {
      sourceId: ESPN_IDS.has(league) ? (l.athlete.id ?? null) : null,
      name: l.athlete.displayName,
      headshotUrl: espnHeadshot(l.athlete.headshot?.href),
      value,
    }
  }
  const categories = new Map<string, string>()
  for (const c of [away, home])
    for (const l of of(s.leaders, c)?.leaders ?? [])
      if (l.name) categories.set(l.name, l.displayName ?? l.name)

  const venue = s.gameInfo?.venue
  const odds = s.pickcenter?.[0]
  // "Series starts 12/28" says nothing; who leads it does.
  const series = s.seasonseries?.find((x) => x.type === 'season')?.summary
  return {
    venue: venue?.fullName
      ? [venue.fullName, venue.address?.city].filter(Boolean).join(', ')
      : null,
    channels: channelsOf(s),
    line: odds?.details ? minus(odds.details) : null,
    overUnder: odds?.overUnder ?? null,
    homeChance: homeChanceOf(s),
    series: series && /lead|tied|won/i.test(series) ? dashed(series) : null,
    away: side(away),
    home: side(home),
    leaders: [...categories]
      .map(([name, label]) => ({
        label,
        away: leader(away, name),
        home: leader(home, name),
      }))
      .filter((l) => l.away || l.home)
      .slice(0, LEADERS),
  }
}

/** A Team's name to compare: "Montréal Canadiens" is "montrealcanadiens". */
const plain = (name: string) =>
  name
    .normalize('NFD')
    .toLowerCase()
    .replace(/[^a-z0-9]/g, '')

export interface PreviewGame {
  league: League
  sourceGameId: string
  sportsDay: string
  startsAt: string
  awayName: string
  homeName: string
}

/** ESPN's event for a Game its own Source numbers differently. */
export function findEvent(
  scoreboard: EspnScoreboard,
  game: Pick<PreviewGame, 'awayName' | 'homeName' | 'startsAt'>,
): string | null {
  const [away, home] = [plain(game.awayName), plain(game.homeName)]
  const name = (
    e: NonNullable<EspnScoreboard['events']>[number],
    at: 'home' | 'away',
  ) =>
    plain(
      e.competitions?.[0]?.competitors?.find((c) => c.homeAway === at)?.team
        .displayName ?? '',
    )
  const off = (date: string) =>
    Math.abs(Date.parse(date) - Date.parse(game.startsAt))
  // The nearest start: a doubleheader's two Games are the same Teams.
  return (
    (scoreboard.events ?? [])
      // To the end of it: ESPN's Athletics are "Athletics Athletics".
      .filter(
        (e) => name(e, 'away').endsWith(away) && name(e, 'home').endsWith(home),
      )
      .sort((x, y) => off(x.date) - off(y.date))
      .at(0)?.id ?? null
  )
}

/** Someone's waiting on the page: one quick try. */
const getJson = jsonFrom('ESPN', { attempts: 1, timeoutMs: 2_500 })

export async function fetchPreview(
  game: PreviewGame,
  get: <T>(url: string) => Promise<T> = getJson,
): Promise<SourcePreview | null> {
  const site = `https://site.api.espn.com/apis/site/v2/sports/${PATHS[game.league]}`
  const event = ESPN_IDS.has(game.league)
    ? game.sourceGameId
    : findEvent(
        await get<EspnScoreboard>(
          `${site}/scoreboard?dates=${game.sportsDay.replaceAll('-', '')}`,
        ),
        game,
      )
  if (!event) return null
  return parsePreview(
    game.league,
    await get<EspnPreviewSummary>(
      `${site}/summary?event=${encodeURIComponent(event)}`,
    ),
  )
}
