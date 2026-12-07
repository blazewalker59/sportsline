/**
 * What a Live Activity card says (docs/adr/0014): a live Game's score and
 * clock, or a Fantasy Matchup's score, fitted to Hark's limits (title 80,
 * status 60, detail 240 characters). Also the Game facts the card and the
 * focus choice read from a Situation's label: how far through a Game is,
 * and whether it's in Clutch. Pure.
 */

import { LIMITS } from './hark'
import type { ActivityContent, EndRequest, HarkStyle, HarkSymbol } from './hark'
import type { League } from '@/lib/model/types'

/** Hark's default accent, for anything without a colour of its own. */
export const DEFAULT_ACCENT = '#5ED8B7'
const WINNING = '#30D158'
const LOSING = '#FF453A'

/** A played Play stays the card's news this long. */
export const PLAY_FRESH_MS = 3 * 60_000

/**
 * `text` in at most `max` UTF-16 units (Hark counts string length), cut at
 * a code point with an ellipsis when it's too long. Whitespace collapses.
 */
export function clip(text: string, max: number): string {
  const s = text.replace(/\s+/g, ' ').trim()
  if (s.length <= max) return s
  let out = ''
  for (const ch of s) {
    if (out.length + ch.length > max - 1) break
    out += ch
  }
  return `${out.trimEnd()}…`
}

// ─── Where a Game is ─────────────────────────────────────────────────────────

export interface Segment {
  /** 1-based: quarter, half, period or inning; 0 when unknown. */
  period: number
  /** Seconds left in it, when there's a clock. */
  clockSec: number | null
  /** Between periods (halftime, an intermission, middle of an inning). */
  between: boolean
  /** MLB: the bottom half. */
  bottom: boolean
}

interface Shape {
  /** Periods in regulation. */
  periods: number
  /** Minutes each (0: innings). */
  minutes: number
}

const SHAPES: Record<League, Shape> = {
  nfl: { periods: 4, minutes: 15 },
  cfb: { periods: 4, minutes: 15 },
  nba: { periods: 4, minutes: 12 },
  cbb: { periods: 2, minutes: 20 },
  nhl: { periods: 3, minutes: 20 },
  mlb: { periods: 9, minutes: 0 },
}

const ORDINAL = /^(\d+)(?:st|nd|rd|th)$/

/**
 * Read a Situation's label ("Q4 1:42", "H2 0:45.3", "3rd 12:10", "End of
 * 2nd", "Halftime", "Bot 9th", "2OT 3:00"), as each Source writes it.
 */
export function parseSegment(league: League, label: string | null): Segment {
  const out: Segment = {
    period: 0,
    clockSec: null,
    between: false,
    bottom: false,
  }
  if (!label) return out
  const text = label.trim()
  if (/^halftime$/i.test(text)) {
    return {
      ...out,
      period: league === 'cbb' ? 1 : 2,
      clockSec: 0,
      between: true,
    }
  }
  const shape = SHAPES[league]
  const ended = /^end of /i.exec(text)
  const body = ended ? text.slice(ended[0].length) : text
  if (league === 'mlb') {
    const m = /^(top|bot|bottom|mid|middle|end)\s+(\d+)/i.exec(body)
    if (!m) return out
    const half = m[1].toLowerCase()
    return {
      ...out,
      period: Number(m[2]),
      bottom: half.startsWith('bot') || half === 'end',
      between: half.startsWith('mid') || half === 'end',
    }
  }
  const [token = '', clock] = body.split(/\s+/, 2)
  let period = 0
  const q = /^[QHP](\d)$/i.exec(token)
  const ot = /^(\d*)OT$/i.exec(token)
  const ord = ORDINAL.exec(token)
  if (q) period = Number(q[1])
  else if (ord) period = Number(ord[1])
  else if (ot) period = shape.periods + (ot[1] ? Number(ot[1]) : 1)
  const c = clock
    ? /^(\d{1,2}):(\d{2})(?:\.\d+)?$|^(\d{1,2})(?:\.\d+)?$/.exec(clock)
    : null
  const clockSec = c
    ? c[3] !== undefined
      ? Number(c[3])
      : Number(c[1]) * 60 + Number(c[2])
    : ended
      ? 0
      : null
  return { ...out, period, clockSec, between: Boolean(ended) }
}

/** How far through a Game is, 0–1 (1 once final; overtime stays under 1). */
export function gameProgress(
  league: League,
  status: string,
  label: string | null,
): number | null {
  if (status === 'final') return 1
  if (status !== 'live' && status !== 'delayed') return 0
  const seg = parseSegment(league, label)
  if (seg.period === 0) return null
  const shape = SHAPES[league]
  let share: number
  if (shape.minutes === 0) {
    // Half-innings done out of 18.
    const halves =
      (seg.period - 1) * 2 + (seg.bottom ? 1 : 0) + (seg.between ? 1 : 0)
    share = halves / (shape.periods * 2)
  } else {
    const len = shape.minutes * 60
    const left = seg.clockSec ?? len / 2
    share =
      ((seg.period - 1) * len + (len - Math.min(len, left))) /
      (shape.periods * len)
  }
  return round2(Math.min(0.99, Math.max(0, share)))
}

/**
 * A close Game in its final stretch (CONTEXT.md, "Clutch"): the last five
 * minutes of regulation or overtime, within a score (eight in football, five
 * in basketball, the NBA's late lead-change rule for Alerts, one goal in
 * hockey), or MLB's 9th inning on within three runs.
 */
export function isClutch(
  league: League,
  status: string,
  label: string | null,
  score: { away: number; home: number },
): boolean {
  if (status !== 'live') return false
  const seg = parseSegment(league, label)
  const margin = Math.abs(score.away - score.home)
  const shape = SHAPES[league]
  if (league === 'mlb') return seg.period >= 9 && margin <= 3
  const late =
    seg.period > shape.periods ||
    (seg.period === shape.periods &&
      !seg.between &&
      (seg.clockSec ?? Infinity) <= 300)
  const within =
    league === 'nhl' ? 1 : league === 'nba' || league === 'cbb' ? 5 : 8
  return late && margin <= within
}

const round2 = (n: number) => Math.round(n * 100) / 100

// ─── Colours ─────────────────────────────────────────────────────────────────

const HEX = /^#[0-9a-f]{6}$/i

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map(
    (i) => parseInt(hex.slice(i, i + 2), 16) / 255,
  )
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

/**
 * A Team's accent as Hark takes it (#RRGGBB, upper case): its primary,
 * or its secondary when the primary would vanish on a dark Lock Screen.
 */
export function teamAccent(
  colors: { primary: string; secondary: string } | null | undefined,
): string {
  if (!colors) return DEFAULT_ACCENT
  for (const c of [colors.primary, colors.secondary])
    if (HEX.test(c) && luminance(c) >= 0.12) return c.toUpperCase()
  return DEFAULT_ACCENT
}

// ─── Cards ───────────────────────────────────────────────────────────────────

export interface GameFacts {
  id: string
  league: League
  status: string
  score: { away: number; home: number }
  segmentLabel: string | null
  away: {
    abbreviation: string
    colors: { primary: string; secondary: string } | null
  }
  home: {
    abbreviation: string
    colors: { primary: string; secondary: string } | null
  }
  /** Football's down and distance, hockey's strength. */
  situationLine?: string | null
}

/** The latest Play worth showing (an Alert candidate or a Notable Play). */
export interface PlayLine {
  /** Its item id, so the same Play isn't news twice. */
  id: string
  /** "Touchdown", "Sack". */
  headline: string
  /** Who did what, briefly. */
  text: string | null
  /** When it was seen (ms). */
  at: number
}

/** What the owner has riding on a Game, as lines. */
export interface GameStakeLines {
  /** Open Predictions on the Game: "Chiefs to win" at its chance. */
  predictions: Array<{ title: string; chance: number | null }>
  /** The owner's own Starters in it and their Fantasy points. */
  starters: Array<{ name: string; points: number | null }>
}

/**
 * A card, plus what it takes to count as a change worth sending:
 * `major` (score, period, a Play, a different focus) goes soon; `minor`
 * (the clock, odds, progress) waits its turn.
 */
export interface Card {
  content: ActivityContent
  /** The thing is over: end the activity with `end`. */
  end: EndRequest | null
  major: string
  minor: string
  league: League | null
}

const scoreLine = (g: GameFacts) =>
  `${g.away.abbreviation} ${g.score.away} – ${g.score.home} ${g.home.abbreviation}`

function segmentText(g: GameFacts): string | null {
  if (g.status === 'delayed') return 'Delayed'
  return g.segmentLabel?.trim() || null
}

/** "KC 20 – 24 DEN · Q4 1:42", dropping the clock before cutting. */
export function gameStatus(g: GameFacts): string {
  const score = scoreLine(g)
  const seg = segmentText(g)
  const full = seg ? `${score} · ${seg}` : score
  if (full.length <= LIMITS.status) return full
  const period = seg?.split(' ')[0]
  const shorter = period ? `${score} · ${period}` : score
  return clip(shorter.length <= LIMITS.status ? shorter : score, LIMITS.status)
}

const pct = (chance: number) => `${Math.round(chance * 100)}%`
const fantasyPoints = (n: number) =>
  n >= 0 ? `+${n.toFixed(1)}` : n.toFixed(1)

/** "Chiefs to win: 64% · Waddle +10.8 fantasy". */
export function stakeLine(stakes: GameStakeLines | null): string | null {
  if (!stakes) return null
  const parts = [
    ...stakes.predictions.map((p) =>
      p.chance === null ? p.title : `${p.title}: ${pct(p.chance)}`,
    ),
  ]
  const starters = stakes.starters.map(
    (s) => `${s.name} ${fantasyPoints(s.points ?? 0)}`,
  )
  if (starters.length > 0) parts.push(`${starters.join(' · ')} fantasy`)
  return parts.length > 0 ? parts.join(' · ') : null
}

function symbolFor(g: GameFacts): HarkSymbol {
  if (g.status === 'final') return 'success'
  if (g.status === 'delayed') return 'terminal'
  return isClutch(g.league, g.status, g.segmentLabel, g.score)
    ? 'warning'
    : 'build'
}

function leadingAccent(g: GameFacts): string {
  const side = g.score.away > g.score.home ? g.away : g.home
  return teamAccent(side.colors)
}

/** A live (or just final) Game's card. */
export function gameCard(
  g: GameFacts,
  stakes: GameStakeLines | null,
  play: PlayLine | null,
  style: HarkStyle,
  now: number,
): Card {
  const title = clip(
    `${g.away.abbreviation} @ ${g.home.abbreviation}`,
    LIMITS.title,
  )
  const recent = play && now - play.at <= PLAY_FRESH_MS ? play : null
  const playText = recent
    ? recent.text
      ? `${recent.headline}: ${recent.text}`
      : recent.headline
    : null
  const stake = stakeLine(stakes)
  const detailRaw =
    [playText, stake].filter(Boolean).join(' · ') || g.situationLine || null
  const detail = detailRaw ? clip(detailRaw, LIMITS.detail) : null
  const progress = gameProgress(g.league, g.status, g.segmentLabel)
  const accentColor = leadingAccent(g)
  const seg = parseSegment(g.league, g.segmentLabel)
  const final = g.status === 'final'
  const content: ActivityContent = {
    title,
    status: final
      ? clip(`Final: ${scoreLine(g)}`, LIMITS.status)
      : gameStatus(g),
    detail,
    progress,
    symbol: symbolFor(g),
    accentColor,
    style,
  }
  return {
    content,
    end: final
      ? {
          status: content.status,
          symbol: 'success',
          detail,
          progress: 1,
          accentColor,
          dismissAfterSeconds: 15 * 60,
        }
      : null,
    major: [
      `game:${g.id}`,
      g.status,
      g.score.away,
      g.score.home,
      seg.period,
      seg.between ? 'b' : '',
      recent?.id ?? '',
    ].join('|'),
    minor: [
      content.status,
      detail ?? '',
      progress ?? '',
      content.symbol,
      style,
    ].join('|'),
    league: g.league,
  }
}

export interface FantasyFacts {
  leagueRowId: string
  leagueName: string
  /** Category league: scores are Categories led. */
  categories: boolean
  mine: { score: number; projected: number | null }
  opponent: { score: number; projected: number | null } | null
  /** Both sides' Starters, by where their Game is. */
  starters: { inPlay: number; toGo: number; done: number }
}

const fantasyScore = (n: number, categories: boolean) =>
  categories ? String(Math.round(n)) : n.toFixed(1)

/** "You 83.3 – 114.2 Opp". */
export function fantasyStatus(f: FantasyFacts): string {
  const mine = fantasyScore(f.mine.score, f.categories)
  if (!f.opponent) return clip(`You ${mine} · bye`, LIMITS.status)
  const opp = fantasyScore(f.opponent.score, f.categories)
  return clip(`You ${mine} – ${opp} Opp`, LIMITS.status)
}

/** A Fantasy Matchup's card while its Starters play. */
export function fantasyCard(f: FantasyFacts, style: HarkStyle): Card {
  const { inPlay, toGo, done } = f.starters
  const total = inPlay + toGo + done
  const parts = [
    inPlay > 0 ? `${inPlay} in play` : null,
    toGo > 0 ? `${toGo} to go` : null,
    inPlay === 0 && toGo === 0 ? 'Done for today' : null,
    !f.categories && f.mine.projected !== null && f.opponent?.projected != null
      ? `proj ${f.mine.projected.toFixed(1)}–${f.opponent.projected.toFixed(1)}`
      : null,
  ]
  const detail = clip(parts.filter(Boolean).join(' · '), LIMITS.detail) || null
  const lead = f.opponent ? f.mine.score - f.opponent.score : 0
  const accentColor = lead > 0 ? WINNING : lead < 0 ? LOSING : DEFAULT_ACCENT
  // Share of the day's Starters' Games played; in-play ones count half.
  const progress = total > 0 ? round2((done + inPlay / 2) / total) : null
  const over = inPlay === 0 && toGo === 0
  const content: ActivityContent = {
    title: clip(f.leagueName, LIMITS.title),
    status: fantasyStatus(f),
    detail,
    progress,
    symbol: over ? 'success' : 'build',
    accentColor,
    style,
  }
  return {
    content,
    end: over
      ? {
          status: content.status,
          symbol: 'success',
          detail,
          progress: 1,
          accentColor,
          dismissAfterSeconds: 15 * 60,
        }
      : null,
    // Fantasy points tick with every stat: the score is minor, the
    // Starters' Games starting and ending are major.
    major: [
      `fantasy:${f.leagueRowId}`,
      inPlay,
      toGo,
      done,
      Math.sign(lead),
    ].join('|'),
    minor: [content.status, detail ?? '', progress ?? '', style].join('|'),
    league: null,
  }
}

/** The settings screen's "Send a test activity". */
export function testCard(style: HarkStyle): Card {
  const content: ActivityContent = {
    title: 'Sportsline',
    status: 'Live Activities are on',
    detail: 'Your most important live game or Matchup shows here.',
    progress: 0.5,
    symbol: 'success',
    accentColor: DEFAULT_ACCENT,
    style,
  }
  return {
    content,
    end: null,
    major: 'test',
    minor: style,
    league: null,
  }
}
