/**
 * The group-chat presentation of the Timeline and of a Game's thread
 * (design direction "Watch Party"). Pure: turns ordered TimelineItems into
 * clusters of bubbles from one team, folded runs of Routine Plays, and
 * centered notices.
 */

import { scoringSummary } from './sides'
import type { GameSummary, ItemFacts, TimelineItem } from '@/lib/model/timeline'
import type { Side } from '@/lib/model/types'

export type Bubble =
  | { type: 'play'; item: TimelineItem }
  | { type: 'fold'; id: string; items: Array<TimelineItem> }

export type FeedEntry =
  | { type: 'notice'; item: TimelineItem }
  | {
      type: 'cluster'
      id: string
      gameId: string
      side: Side
      bubbles: Array<Bubble>
    }

/** A run of this many Routine Plays (or more) folds into one "+N plays" bubble. */
const MIN_FOLD = 2

/**
 * Group items (already in display order) into chat clusters: consecutive
 * Plays by the same team in the same Game share one avatar. Milestones and
 * Plays with no acting team are notices.
 */
export function buildChat(
  items: ReadonlyArray<TimelineItem>,
  options: { fold: boolean },
): Array<FeedEntry> {
  const entries: Array<FeedEntry> = []
  for (const item of items) {
    if (item.kind === 'milestone' || !item.side) {
      entries.push({ type: 'notice', item })
      continue
    }
    const last = entries.at(-1)
    if (
      last?.type === 'cluster' &&
      last.gameId === item.gameId &&
      last.side === item.side
    ) {
      last.bubbles.push({ type: 'play', item })
    } else {
      entries.push({
        type: 'cluster',
        id: item.id,
        gameId: item.gameId,
        side: item.side,
        bubbles: [{ type: 'play', item }],
      })
    }
  }
  if (options.fold) {
    for (const e of entries)
      if (e.type === 'cluster') e.bubbles = foldRoutine(e.bubbles)
  }
  return entries
}

function isRoutine(b: Bubble): boolean {
  return (
    b.type === 'play' &&
    b.item.kind === 'play' &&
    b.item.significance === 'routine'
  )
}

function foldRoutine(bubbles: Array<Bubble>): Array<Bubble> {
  const out: Array<Bubble> = []
  let run: Array<TimelineItem> = []
  const flush = () => {
    if (run.length >= MIN_FOLD)
      out.push({ type: 'fold', id: `fold:${run[0].id}`, items: run })
    else out.push(...run.map((item) => ({ type: 'play' as const, item })))
    run = []
  }
  for (const b of bubbles) {
    if (isRoutine(b) && b.type === 'play') run.push(b.item)
    else {
      flush()
      out.push(b)
    }
  }
  flush()
  return out
}

interface Detail {
  strength?: string | null
  yards?: number | null
  down?: number | null
}

function detailOf(item: ItemFacts): Detail {
  return item.detail &&
    typeof item.detail === 'object' &&
    !Array.isArray(item.detail)
    ? (item.detail as Detail)
    : {}
}

const MLB_HIT_SCORING: Record<string, string> = {
  single: 'RBI single',
  double: 'RBI double',
  triple: 'RBI triple',
  sac_fly: 'Sac fly',
  sac_bunt: 'Sac bunt',
  field_error: 'Run scores on an error',
  wild_pitch: 'Run scores on a wild pitch',
  passed_ball: 'Run scores on a passed ball',
  balk: 'Run scores on a balk',
  walk: 'Run walks in',
  hit_by_pitch: 'Run scores, hit by pitch',
}

/**
 * The big line on an item's card: a Scoring Play's or Overturn's headline,
 * a Notable Play's short lead, else null. The server sends it as the
 * item's `headline` (src/lib/live/rows.ts), so clients don't map Play
 * Types themselves.
 */
export function itemHeadline(item: ItemFacts): string | null {
  if (item.kind === 'overturn' || item.significance === 'scoring')
    return scoringHeadline(item)
  return notableLead(item)
}

/** A Scoring Play's or Overturn's short "who did what", else null. */
export function itemSummary(item: ItemFacts): string | null {
  return item.kind === 'overturn' || item.significance === 'scoring'
    ? scoringSummary(item)
    : null
}

/** The big line on a Scoring bubble ("Touchdown", "Power-play goal"…). */
export function scoringHeadline(item: ItemFacts): string {
  if (item.kind === 'overturn') return 'Overturned'
  const type = item.playType ?? ''
  switch (item.league) {
    case 'nfl':
    case 'cfb':
      if (type === 'Interception Return Touchdown') return 'Pick six'
      if (type.includes('Touchdown')) return 'Touchdown'
      if (type === 'Field Goal Good') return 'Field goal'
      if (type === 'Safety') return 'Safety'
      return 'Score'
    case 'mlb':
      if (type === 'home_run') return 'Home run'
      return MLB_HIT_SCORING[type] ?? 'Run scores'
    case 'nhl': {
      const strength = detailOf(item).strength
      if (strength === 'power play') return 'Power-play goal'
      if (strength === 'shorthanded') return 'Shorthanded goal'
      if (strength === 'empty net') return 'Empty-net goal'
      return 'Goal'
    }
    case 'nba':
    case 'cbb': {
      const points = (detailOf(item) as { points?: number }).points ?? 0
      if (/Free Throw/i.test(type)) return 'Free throw'
      if (points === 3) return 'Three-pointer'
      if (/Dunk/i.test(type)) return 'Dunk'
      if (/Layup|Finger Roll/i.test(type)) return 'Layup'
      return 'Bucket'
    }
  }
}

/** A short bold lead for a Notable bubble ("Sack.", "36 yards."), or null. */
export function notableLead(item: ItemFacts): string | null {
  if (item.significance !== 'notable') return null
  const type = item.playType ?? ''
  const d = detailOf(item)
  switch (item.league) {
    case 'nfl':
    case 'cfb':
      if (type === 'Sack') return 'Sack'
      if (type === 'Pass Interception Return') return 'Interception'
      if (type.startsWith('Fumble')) return 'Fumble'
      if (type === 'Field Goal Missed') return 'No good'
      if (type.startsWith('Blocked')) return 'Blocked'
      if (d.yards && d.yards >= 20) return `${d.yards} yards`
      if (d.down === 4) return '4th down'
      return null
    case 'mlb':
      if (type.startsWith('stolen_base')) return 'Stolen base'
      if (
        type.startsWith('caught_stealing') ||
        type.startsWith('pickoff_caught')
      )
        return 'Caught stealing'
      if (type.startsWith('pickoff')) return 'Picked off'
      if (type.includes('double_play')) return 'Double play'
      if (type === 'triple_play') return 'Triple play'
      if (type === 'double') return 'Double'
      if (type === 'triple') return 'Triple'
      return null
    case 'nhl':
      if (type === 'fight') return 'Fight'
      if (type === 'penalty') return 'Penalty'
      return null
    case 'nba':
    case 'cbb': {
      const text = item.description
      if (/\bblocks\b/.test(text)) return 'Block'
      if (/\bsteals\)/.test(text)) return 'Steal'
      if (/flagrant/i.test(type)) return 'Flagrant'
      if (/technical/i.test(type)) return 'Technical'
      if (/challenge|review/i.test(type)) return 'Review'
      if (/jump ?ball/i.test(type)) return 'Jump ball'
      return null
    }
  }
}

/** Who is "typing" in a live Game, and what the typing indicator says. */
export interface Typing {
  gameId: string
  /** The team with the ball / at bat, or null when neither (hockey). */
  side: Side | null
  text: string
}

interface MlbSituation {
  outs?: number
  onFirst?: boolean
  onSecond?: boolean
  onThird?: boolean
  batter?: string | null
}
interface NflSituation {
  downDistance?: string | null
  possession?: string | null
}
interface NhlSituation {
  strength?: string | null
}

export function typingFor(game: GameSummary): Typing | null {
  if (game.status !== 'live' || !game.situation) return null
  const label = game.situation.segmentLabel
  const detail = (game.situation.detail ?? {}) as MlbSituation &
    NflSituation &
    NhlSituation
  switch (game.league) {
    case 'mlb': {
      const side: Side | null = label.startsWith('Top')
        ? 'away'
        : label.startsWith('Bot')
          ? 'home'
          : null
      const outs = detail.outs ?? 0
      const on = [
        detail.onFirst && '1st',
        detail.onSecond && '2nd',
        detail.onThird && '3rd',
      ].filter(Boolean)
      const parts = [
        label,
        `${outs} out`,
        on.length ? `on ${on.join(' & ')}` : null,
        detail.batter ? `${detail.batter} up` : null,
      ]
      return { gameId: game.id, side, text: parts.filter(Boolean).join(' · ') }
    }
    case 'nfl':
    case 'cfb': {
      const side: Side | null =
        detail.possession === game.homeTeam.abbreviation
          ? 'home'
          : detail.possession === game.awayTeam.abbreviation
            ? 'away'
            : null
      return {
        gameId: game.id,
        side,
        text: [detail.downDistance, label].filter(Boolean).join(' · '),
      }
    }
    case 'nhl':
      return {
        gameId: game.id,
        side: null,
        text: [label, detail.strength].filter(Boolean).join(' · '),
      }
    case 'nba':
    case 'cbb':
      return { gameId: game.id, side: null, text: label }
  }
}

/** Relative luminance (WCAG) of a `#rrggbb` color, 0–1; null if unparseable. */
function luminance(hex: string): number | null {
  const m = hex
    .replace('#', '')
    .match(/^([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i)
  if (!m) return null
  const [r, g, b] = m.slice(1).map((h) => {
    const c = parseInt(h, 16) / 255
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

/** WCAG contrast ratio between two `#rrggbb` colors (1–21). */
export function contrast(a: string, b: string): number {
  const la = luminance(a) ?? 0
  const lb = luminance(b) ?? 0
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05)
}

/** The page backgrounds a filled bubble sits on (styles.css --background). */
const BACKGROUNDS = { light: '#e9e8e3', dark: '#111111' } as const
/** Below this, a fill melts into the page. */
const MIN_EDGE_CONTRAST = 1.6

/**
 * An edge for a team-color fill that would blend into the page in a theme
 * (the Texans' navy in dark, a gold in light): a quiet neutral hairline,
 * the same for every team. Null where the fill already stands out.
 */
export function fillEdges(fill: string): {
  light: string | null
  dark: string | null
} {
  const low = (theme: keyof typeof BACKGROUNDS) =>
    contrast(fill, BACKGROUNDS[theme]) < MIN_EDGE_CONTRAST
  return {
    light: low('light') ? 'rgb(0 0 0 / 0.14)' : null,
    dark: low('dark') ? 'rgb(255 255 255 / 0.2)' : null,
  }
}

/** Readable text on a team-color fill: near-black on light colors, white on dark. */
export function textOn(hex: string): string {
  const l = luminance(hex)
  if (l === null) return '#ffffff'
  return l > 0.4 ? '#111318' : '#ffffff'
}

/**
 * A team's bubble color: its primary, in both themes, so every one of the
 * team's bubbles (tinted or a full Scoring fill) reads as the same team.
 */
export function bubbleTints(
  colors: { primary: string; secondary: string } | null | undefined,
): {
  light: string
  dark: string
} | null {
  if (!colors) return null
  return { light: colors.primary, dark: colors.primary }
}

/** One hex color over another at an amount, as `color-mix(in srgb)` does. */
export function mix(over: string, under: string, amount: number): string {
  const ch = (hex: string, i: number) => parseInt(hex.slice(i, i + 2), 16)
  return `#${[1, 3, 5]
    .map((i) =>
      Math.round(ch(over, i) * amount + ch(under, i) * (1 - amount))
        .toString(16)
        .padStart(2, '0'),
    )
    .join('')}`
}

const THEMES = ['light', 'dark'] as const
type Themed = Record<(typeof THEMES)[number], string>
const themed = (of: (theme: (typeof THEMES)[number]) => string): Themed => ({
  light: of('light'),
  dark: of('dark'),
})

/** styles.css --bubble, and how much of a team's color a bubble takes. */
const BUBBLE = { light: '#f5f4ef', dark: '#1d1d1d' } as const
const BUBBLE_TINT = { light: 0.5 * 0.15, dark: 0.2 * 0.5 } as const

/** A team's bubble as drawn (ChatParts tintStyle, styles.css .team-tint). */
export function bubbleFill(
  colors: { primary: string; secondary: string } | null | undefined,
): Themed {
  return themed((t) =>
    colors ? mix(colors.primary, BUBBLE[t], BUBBLE_TINT[t]) : BUBBLE[t],
  )
}

/** The furthest a card's tint takes it (styles.css --surface, --subject-tint). */
const CARD: Themed = { light: '#f0efea', dark: '#252525' }

/** styles.css .field-state: its color, and how strong at the cell's edge. */
const FIELD = { light: '#d99a06', dark: '#f5c451' } as const
const RED_ZONE = { light: '#b33600', dark: '#ff6a2b' } as const
const FIELD_WASH = { light: 0.18, dark: 0.26 } as const

/** A Starter's cell while their unit is on the field, where it's strongest. */
export function fieldFill(redZone: boolean): Themed {
  return themed((t) =>
    mix((redZone ? RED_ZONE : FIELD)[t], CARD[t], FIELD_WASH[t]),
  )
}

/** styles.css .on-court: the lit orange, and how much of it. */
const COURT = '#ff4f00'
const COURT_WASH = { light: 0.08, dark: 0.12 } as const

/** The row or cell of a Player on the court. */
export const COURT_FILL: Themed = themed((t) =>
  mix(COURT, CARD[t], COURT_WASH[t]),
)

/** What text needs against what it's on (WCAG AA). */
const READABLE = 4.5

/**
 * A color as it is where it reads on `on`, else moved toward white or black
 * 2% at a time until it does. The phone and the Mac do the same (native
 * ui/signal.rs `readable`).
 */
export function readable(ink: string, on: string): string {
  if (contrast(ink, on) >= READABLE) return ink
  const toward =
    contrast('#ffffff', on) > contrast('#000000', on) ? '#ffffff' : '#000000'
  for (let step = 1; step < 50; step++) {
    const c = mix(toward, ink, step / 50)
    if (contrast(c, on) >= READABLE + 0.05) return c
  }
  return toward
}

/** How far a team's color is pulled toward black or white to be an ink. */
export const INK = { light: 0.72, dark: 0.68 } as const

/**
 * A team's player names, readable on `on` in both themes: the primary
 * darkened on light, and on dark the brighter of its two colors lightened (a
 * navy or black name would vanish there). `quiet` is a tackler's name.
 */
export function nameColors(
  colors: { primary: string; secondary: string } | null | undefined,
  on: Themed = CARD,
  quiet = false,
): Themed | null {
  if (!colors) return null
  const base = inkBase(colors)
  return themed((t) => {
    const ink = mix(base[t], t === 'light' ? '#000000' : '#ffffff', INK[t])
    return readable(quiet ? mix(ink, on[t], 0.8) : ink, on[t])
  })
}

/** The one of a team's colors its ink starts from, in each theme. */
export function inkBase(colors: {
  primary: string
  secondary: string
}): Themed {
  const p = luminance(colors.primary) ?? 0
  const s = luminance(colors.secondary) ?? 0
  return {
    light: colors.primary,
    dark: s > p ? colors.secondary : colors.primary,
  }
}
