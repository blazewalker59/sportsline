/**
 * The shared, League-agnostic model every Source adapter produces
 * (CONTEXT.md). Nothing here carries a Source's own shapes; Source IDs appear
 * only as opaque `SourceRef`s that the identity layer maps to Sportsline IDs
 * (docs/adr/0002).
 */

import type { Conference } from './leagues'

export const LEAGUES = ['mlb', 'nba', 'nfl', 'cfb', 'cbb', 'nhl'] as const
export type League = (typeof LEAGUES)[number]

/**
 * College Leagues (CONTEXT.md, "Opt-in"): far too many Games to follow
 * every one live, so only those a Viewer opts into are, by an open
 * Prediction on the Game or a Follow on one of its teams.
 */
export const COLLEGE_LEAGUES: ReadonlyArray<League> = ['cfb', 'cbb']

export const isCollege = (league: League): boolean =>
  COLLEGE_LEAGUES.includes(league)

export const SIGNIFICANCES = ['scoring', 'notable', 'routine'] as const
export type Significance = (typeof SIGNIFICANCES)[number]

export type Side = 'away' | 'home'

/** League-specific payloads (Play Detail, Situation) are plain JSON. */
export type Json =
  string | number | boolean | null | Array<Json> | { [key: string]: Json }

export type GameStatus =
  'scheduled' | 'live' | 'delayed' | 'final' | 'postponed'

/** A break in a live Game's play (GameSnapshot.pause). */
export type Pause = 'long' | 'short'

export interface Score {
  away: number
  home: number
}

/** A Source's own id for a Team or Player, opaque outside the adapter. */
export interface SourceRef {
  sourceId: string
  name: string
}

export interface SourceTeam extends SourceRef {
  abbreviation: string
  /** A logo that reads on a dark background, from the Source's CDN. */
  logoUrl: string | null
  /** College football, in a Game: the team's AP Top 25 rank then, if ranked. */
  rank?: number | null
  /** College football, in a Game: the team's major conference then, if any. */
  conference?: Conference | null
}

export interface InvolvedPlayer extends SourceRef {
  /** League-specific role in the Play: batter, pitcher, runner, fielder… */
  role: string
}

export type MilestoneKind =
  'start' | 'segment_end' | 'final' | 'delay' | 'postponed'

interface ItemBase {
  /** Stable key for this item within its Game, assigned by the adapter. */
  key: string
  /** Order within the Game; later items have larger values. */
  sequence: number
  occurredAt: string
  /**
   * The Source gave no wall-clock time, so `occurredAt` is estimated from
   * the game clock. A LiveGame replaces it with the time it first saw the
   * item, except while backfilling a Game's earlier history.
   */
  timeEstimated?: boolean
  /** e.g. "Top 4th", "Q3 4:12", "2nd 13:05". */
  segmentLabel: string
  /** Score once this item is complete. */
  score: Score
  description: string
}

/** A Play as an adapter reports it (CONTEXT.md, "Play"). */
export interface SourcePlay extends ItemBase {
  kind: 'play'
  /** League-specific Play Type, e.g. "home_run", "stolen_base_2b". */
  playType: string
  significance: Significance
  /** The side whose action this Play is (batting team in MLB). */
  side: Side | null
  involved: Array<InvolvedPlayer>
  /**
   * Players credited with a stat by this Play without being named in it
   * (e.g. the pitcher charged with an inherited runner's run). Not Involved
   * Players, so they never match a Player Follow.
   */
  credits: Array<SourceRef & { credit: string }>
  /** League-specific Play Detail payload (Pitches, hit data…). */
  detail: Json
}

/** A Game Milestone as an adapter reports it (CONTEXT.md, "Game Milestone"). */
export interface SourceMilestone extends ItemBase {
  kind: 'milestone'
  milestone: MilestoneKind
}

export type SourceItem = SourcePlay | SourceMilestone

/** A Game's Situation (CONTEXT.md, "Situation"), League-specific beyond the basics. */
export interface Situation {
  segmentLabel: string
  /** League-specific context: count and runners in MLB, etc. */
  detail: Json
}

/**
 * A Game's box score in a League-agnostic table shape: a linescore by
 * segment plus stat tables per side. `TPlayer` is how a row names its player: a
 * SourceRef from the adapter, a Sportsline id once stored.
 */
interface Box<TPlayer> {
  linescore: {
    segments: Array<string>
    away: Array<number | null>
    home: Array<number | null>
    totalColumns: Array<string>
    awayTotals: Array<number>
    homeTotals: Array<number>
  }
  tables: Array<BoxTable<TPlayer>>
  /**
   * The teams' totals side by side (Total yards, Rebounds, Hits), as the
   * Source counts them. Absent from boxes stored before the Source gave
   * them; lib/games/teamStats derives what it can from the tables then.
   */
  teamStats?: Array<TeamStat>
}

/** One team total for both sides, as shown ("9-18", "31:20", "463"). */
export interface TeamStat {
  label: string
  away: string
  home: string
  /**
   * How the two compare: as numbers (the default), as made of attempted
   * ("9-18" → 50%), by the first figure ("8-78" penalties → 8), or as a
   * clock ("31:20" possession).
   */
  compare?: 'rate' | 'first' | 'clock'
  /** Fewer is better (turnovers, penalties). */
  lower?: boolean
}

interface BoxTable<TPlayer> {
  side: Side
  title: string
  columns: Array<string>
  rows: Array<{
    player: TPlayer
    /** e.g. position. */
    note: string | null
    /** Entered the Game as a substitute. */
    sub: boolean
    values: Array<string | number>
  }>
}

export type SourceBox = Box<SourceRef>
/** A box score as stored: players by Sportsline id (null if never resolved). */
export type GameBox = Box<{ id: string | null; name: string }>

/** Everything an adapter knows about one Game at one moment. */
export interface GameSnapshot {
  league: League
  sourceGameId: string
  status: GameStatus
  startsAt: string
  /** The Sports Day the Source files this Game under (YYYY-MM-DD). */
  sportsDay: string
  away: SourceTeam
  home: SourceTeam
  score: Score
  situation: Situation | null
  /** Every completed Play and Game Milestone so far, in any order. */
  items: Array<SourceItem>
  box: SourceBox | null
  /** Source's suggested seconds before the next poll, if it gives one. */
  pollHintSeconds?: number
  /**
   * A live Game stopped between segments, so nothing new is coming for a
   * while: `long` at halftime or an intermission, `short` between quarters
   * or half-innings. Absent while play is on.
   */
  pause?: Pause
  /**
   * Why the Source answered with less than usual this time (e.g. Plays
   * without who was involved), when it fell back.
   */
  fallback?: string
  /**
   * `box` is only what the Plays give (the Source's box score failed): it
   * shouldn't replace a full one already stored.
   */
  boxPartial?: boolean
}

/** A Game on a League's schedule, before its play-by-play is fetched. */
export interface ScheduledGame {
  league: League
  sourceGameId: string
  status: GameStatus
  startsAt: string
  sportsDay: string
  away: SourceTeam
  home: SourceTeam
  score: Score
  /** A Final decided in overtime or a shootout (for NHL records). */
  overtime?: boolean
}

/** A League's Teams and their identity, as a Team page asks a Source. */
interface SourceTeamRef {
  sourceId: string
  abbreviation: string
}

/** A Player as a Source's roster lists them. */
interface SourcePlayer extends SourceRef {
  /** Source id of the Team they currently play for, if any. */
  teamSourceId: string | null
  position: string | null
  /** A headshot from the Source's CDN, if it has one. */
  headshotUrl?: string | null
}

/** A League's Teams and Players, for the nightly roster sync. */
export interface SourceRoster {
  teams: Array<SourceTeam>
  players: Array<SourcePlayer>
}

/** One League's Source, behind the boundary (CONTEXT.md, "Source"). */
export interface SourceAdapter {
  league: League
  /** Names this Source in the identity mapping, e.g. "mlb-statsapi". */
  source: string
  schedule: (sportsDay: string) => Promise<Array<ScheduledGame>>
  snapshot: (sourceGameId: string) => Promise<GameSnapshot>
  roster: (season: number) => Promise<SourceRoster>
  /** One Team's season: regular season and postseason Games, past and to come. */
  teamSchedule: (team: SourceTeamRef) => Promise<Array<ScheduledGame>>
  /** A Player's season, recent games, next game and news, as the Source has them. */
  playerOverview: (
    sourceId: string,
    teamSourceId: string | null,
  ) => Promise<PlayerOverview | null>
}

/** A Player at a glance, from their Source (a Player's page and sheet). */
export interface PlayerOverview {
  /** Season stats, e.g. "2026 Passing": labelled values. */
  season: {
    title: string
    /** `group` splits a mixed line: Passing, then Rushing. */
    stats: Array<{ label: string; value: string; group?: string }>
  } | null
  /** Recent Games, newest first, each with the Player's line. */
  recent: Array<{
    date: string
    opponent: string
    home: boolean
    result: string | null
    score: string | null
    line: string
    /** The game's headline stat (form.label), for the form chart. */
    value: number | null
  }>
  /**
   * What the form chart shows: the headline stat ("Rec yds", "PTS", "K")
   * and its season per-game average (or the recent games' mean).
   */
  form: {
    label: string
    average: number | null
    /** "Season avg" or "5-game avg". */
    averageLabel: string
  } | null
  next: { date: string; opponent: string; home: boolean } | null
  news: Array<{
    headline: string
    published: string | null
    url: string | null
  }>
  /** The latest fantasy note (e.g. Rotowire's), if any. */
  note: { headline: string; story: string | null } | null
  /** Fantasy standing, e.g. "QB15 · 90% owned". */
  fantasy: string | null
}
