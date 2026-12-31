/**
 * The image of a Prediction that made money, won or cashed out, a Viewer can
 * share (CONTEXT.md, "Winning image"). What it says and where each thing goes are worked out here, once;
 * a browser and an iPhone only carry out the marks, so the image itself is
 * made on the Viewer's own device and never by the server. Pure.
 *
 * Nothing on it names Kalshi, an account or an id, and it has no logos.
 */

import type { z } from 'zod'
import type { posterMarkSchema, postersSchema } from '@/lib/api/schemasExtras'
import type { PredictionView } from './read'
import type { TeamRef } from '@/lib/model/timeline'
import { washColor } from '@/lib/brand/subject'
import { legTeam } from '@/lib/kalshi/legTeam'
import { SPREAD, TOTAL, WINNER, WINS, cleanTitle } from '@/lib/kalshi/legTitle'
import { formatNumber } from '@/lib/time/format'
import { contrast } from '@/lib/timeline/chat'

export type PosterMark = z.output<typeof posterMarkSchema>
export type Posters = z.output<typeof postersSchema>
export type Poster = Posters['post']

type Leg = PredictionView['legs'][number]
type Won = Pick<
  PredictionView,
  | 'status'
  | 'result'
  | 'contracts'
  | 'payout'
  | 'pnl'
  | 'sold'
  | 'entryChance'
  | 'legs'
>

// ---------------------------------------------------------------- The money

/** Half a cent: sums of cents in floating point. */
const EVEN = 0.005

/**
 * What it cost (fee included), paid and made; null when it can't be said
 * for certain, and then there's nothing to share. Every contract has to have
 * paid its dollar: a sale along the way, or a Leg settled in between, makes
 * the payout something else.
 */
export function winnings(
  p: Omit<Won, 'entryChance' | 'legs' | 'sold'>,
): { paid: number; payout: number; profit: number } | null {
  if (p.status !== 'settled' || p.result !== 'won') return null
  if (p.payout === null || p.pnl === null || p.pnl < 0.01) return null
  if (Math.abs(p.payout - p.contracts) > EVEN) return null
  const paid = p.payout - p.pnl
  if (paid < 0.01) return null
  return { paid, payout: p.payout, profit: p.pnl }
}

/**
 * The same for one cashed out, from the profit its own page shows (sold.ts:
 * every sale, any settlement and every fee). All of it sold is over then,
 * whatever its Legs do next; with only part of it sold, the rest has to have
 * settled, however that went. Null while any is held, or when it isn't known
 * or made nothing.
 */
export function cashedOut(
  p: Omit<Won, 'entryChance' | 'legs' | 'sold'> & { sold?: number | null },
): { paid: number; payout: number; profit: number; all: boolean } | null {
  if (p.status === 'open' || !p.sold) return null
  if (p.payout === null || p.pnl === null || !(p.pnl >= 0.01)) return null
  const paid = p.payout - p.pnl
  if (!(paid >= 0.01)) return null
  return {
    paid,
    payout: p.payout,
    profit: p.pnl,
    all: p.status === 'closed',
  }
}

const whole = (n: number) => Math.abs(n - Math.round(n)) < EVEN

/** "$10.65", "$125.00" and "+$114.35", rounded alike so they still add up. */
export function amounts(w: { paid: number; payout: number; profit: number }) {
  const dollars = w.profit >= 1000 || (whole(w.paid) && whole(w.payout))
  const unit = dollars ? 1 : 100
  const paid = Math.round(w.paid * unit)
  const payout = Math.round(w.payout * unit)
  const say = (n: number) =>
    `$${formatNumber(n / unit, {
      minimumFractionDigits: dollars ? 0 : 2,
      maximumFractionDigits: dollars ? 0 : 2,
    })}`
  return {
    paid: say(paid),
    payout: say(payout),
    profit: `+${say(payout - paid)}`,
  }
}

/** What came back for each dollar in, fee included: "11.7×". */
export function multiplier(w: { paid: number; payout: number }): string {
  const x = w.payout / w.paid
  // Never up to a round number it didn't reach.
  const n = x >= 100 ? Math.floor(x) : Math.floor(x * 10 + 1e-6) / 10
  return `${formatNumber(n)}×`
}

// ---------------------------------------------------------------- The Legs

export interface PosterLeg {
  name: string
  detail: string
  /** What it came to; null when it isn't known for certain. */
  figure: string | null
  team: TeamRef | null
}

/** A Leg in two short lines and a number, from its market's title. */
export function posterLeg(leg: Leg): PosterLeg {
  const g = leg.game
  const team = legTeam(leg)
  const no = leg.side === 'no'
  const fullName = (team === g?.awayTeam ? g?.awayTeam : g?.homeTeam)?.name
  const other =
    g && team ? (team === g.awayTeam ? g.homeTeam : g.awayTeam) : null
  const own = g && team ? g.score[team === g.awayTeam ? 'away' : 'home'] : 0
  const theirs = g && team ? g.score[team === g.awayTeam ? 'home' : 'away'] : 0
  const final = g?.status === 'final'
  const score = final && team ? `${own}–${theirs}` : null
  const at = g ? `${g.awayTeam.abbreviation} at ${g.homeTeam.abbreviation}` : ''
  const p = leg.progress
  // A count that doesn't bear the result out (a box score that never came, a
  // later correction) is left off.
  const count =
    final && p && !p.margin && p.current >= p.target !== no
      ? String(p.current)
      : null

  const title = cleanTitle(leg.title)

  // "Washington vs Texas Winner", "Arizona vs Los Angeles C … game: Arizona wins"
  const winner =
    WINS.exec(title)?.[1] ?? (WINNER.test(title) && team ? fullName : null)
  if (winner) {
    const right = score !== null && own !== theirs && own > theirs !== no
    const over = other ? `over ${other.abbreviation}` : 'to win'
    return {
      name: named(winner, fullName),
      detail: no ? 'to lose' : over,
      figure: right ? score : null,
      team,
    }
  }
  const spread = SPREAD.exec(title)
  if (spread) {
    const covered = own - theirs > Number(spread[2])
    return {
      name: named(spread[1], fullName),
      detail: `${no ? 'not ' : ''}by over ${spread[2]}`,
      figure: covered !== no ? score : null,
      team,
    }
  }
  // "Over 45.5 points scored", "Will there be over 57.5 points scored", "Buffalo over 35.5 points scored"
  const total = TOTAL.exec(title)
  if (total) {
    const line = `${no ? 'under' : 'over'} ${total[2]}`
    const whose = total[1].replace(/:$/, '')
    return whose
      ? { name: named(whose, fullName), detail: line, figure: count, team }
      : { name: capital(line), detail: at, figure: count, team: null }
  }
  const prop = /^(.+?): (.+)$/.exec(title)
  if (prop) {
    const [, name, what] = prop
    const plus = /^([\d.]+)\+ (.+)$/.exec(what)
    return {
      name,
      detail: !no ? what : plus ? `under ${plus[1]} ${plus[2]}` : `not ${what}`,
      figure: count,
      team,
    }
  }
  return { name: no ? `Not ${title}` : title, detail: at, figure: count, team }
}

/**
 * A Leg of one cashed out, which may not have won or even be over: where it
 * stood when the image was made, so nothing on it reads as a win that wasn't.
 */
export function standingLeg(leg: Leg): PosterLeg {
  const said = posterLeg(leg)
  const game = leg.game?.status
  const figure = leg.settled
    ? 'Settled'
    : leg.status === 'won'
      ? (said.figure ?? 'Won')
      : leg.status === 'lost'
        ? 'Lost'
        : game === 'live' || game === 'delayed'
          ? 'Live'
          : game === 'final'
            ? 'Final'
            : game === 'postponed'
              ? 'Postponed'
              : 'To play'
  return { ...said, figure }
}

/** Kalshi tells a city's two Teams apart by a letter ("Los Angeles L"). */
const named = (name: string, full: string | undefined) =>
  full && / [A-Z]$/.test(name) && full.startsWith(name.slice(0, -1))
    ? full
    : name

const capital = (t: string) => t.charAt(0).toUpperCase() + t.slice(1)

// ---------------------------------------------------------------- The drawing

const INK = '#ecebe6'
const PAPER = '#111111'
const MUTED = '#a3a29c'
const GAIN = '#3fb26b'
const LIVE = '#ff4f00'
/** A Leg with no Team to color it. */
const PLAIN = '#2b2b2a'

const WIDTH = 1080
const EDGE = 72
const INNER = WIDTH - 2 * EDGE
/** More Legs than this and the last row counts the rest. */
const ROWS = 6

/** The mark, as the app's icon has it: o is lit. */
const MARK = ['.####', '#....', '#....', '.###o', '....#', '....#', '####.']

/** How the two shapes differ. A story keeps clear of what's laid over it. */
const SHAPES = {
  post: { height: 1350, top: 0, clear: 0 },
  story: { height: 1920, top: 190, clear: 250 },
} as const

type Text = Extract<PosterMark, { kind: 'text' }>
const words = (
  t: Pick<Text, 'text' | 'x' | 'y' | 'size'> & Partial<Text>,
): Text => ({
  kind: 'text',
  face: 'sans',
  weight: 700,
  color: INK,
  align: 'left',
  tracking: -0.01,
  maxWidth: INNER,
  middle: false,
  ...t,
})
const box = (
  x: number,
  y: number,
  width: number,
  height: number,
  color: string,
  radius = 0,
): PosterMark => ({ kind: 'box', x, y, width, height, color, radius })

/** About how wide a heavy number is drawn, for the room left beside it. */
const roughly = (t: string, size: number) =>
  [...t].reduce((w, c) => w + (/[\d$+×]/.test(c) ? 0.68 : 0.5), 0) * size

/** A state in words ("Live") rather than a score or a count. */
const isWord = (figure: string) => !/\d/.test(figure)

const inkOn = (color: string) =>
  contrast('#ffffff', color) >= 4.5 ||
  contrast('#ffffff', color) >= contrast(PAPER, color)
    ? '#ffffff'
    : PAPER

interface Said {
  date: string
  /** Over the big number, the number, and the line under it. */
  label: string
  /** Small, across from the label. */
  note: string
  hero: string
  left: string
  right: string
  tone: string
}

function draw(
  said: Said,
  legs: ReadonlyArray<PosterLeg>,
  shape: keyof typeof SHAPES,
): Poster {
  const { height, top, clear } = SHAPES[shape]
  const marks: Array<PosterMark> = []
  const dot = 7.4
  MARK.forEach((line, y) =>
    [...line].forEach((c, x) => {
      if (c === '.') return
      const color = c === 'o' ? LIVE : INK
      marks.push(
        box(EDGE + x * 9.8, top + 62 + y * 9.8, dot, dot, color, dot / 2),
      )
    }),
  )
  const row = { y: top + 114, face: 'dots', size: 58, tracking: 0 } as const
  marks.push(
    words({ ...row, text: 'sportsline', x: EDGE + 68, weight: 900 }),
    words({
      text: said.date.toUpperCase(),
      x: WIDTH - EDGE,
      y: top + 111,
      size: 36,
      face: 'mono',
      align: 'right',
      color: MUTED,
      tracking: 0,
    }),
    words({
      text: said.label.toUpperCase(),
      x: EDGE,
      y: top + 220,
      size: 46,
      face: 'mono',
      color: said.tone,
      tracking: 0.02,
    }),
    words({
      text: said.hero,
      x: EDGE,
      y: top + 348,
      size: 268,
      weight: 800,
      color: said.tone,
      tracking: -0.012,
      middle: true,
    }),
    words({
      text: said.left,
      x: EDGE,
      y: top + 532,
      size: 56,
      weight: 650,
      maxWidth: 700,
    }),
  )
  if (said.note)
    marks.push(
      words({
        text: said.note.toUpperCase(),
        x: WIDTH - EDGE,
        y: top + 220,
        size: 36,
        face: 'mono',
        align: 'right',
        color: MUTED,
        tracking: 0,
        maxWidth: 620,
      }),
    )
  if (said.right)
    marks.push(
      words({
        text: said.right,
        x: WIDTH - EDGE,
        y: top + 532,
        size: 56,
        weight: 650,
        align: 'right',
        color: MUTED,
        maxWidth: 220,
      }),
    )

  const from = top + 588
  const to = height - clear
  if (legs.length === 1) marks.push(...alone(legs[0], from, to, height))
  else marks.push(...rows(legs, from, to, height))
  return { width: WIDTH, height, background: PAPER, marks }
}

const wash = (t: TeamRef | null) =>
  t?.colors ? washColor(t.colors, 'dark') : PLAIN

/** A single: its one Leg, as large as it goes. */
function alone(
  leg: PosterLeg,
  from: number,
  to: number,
  end: number,
): Array<PosterMark> {
  const color = wash(leg.team)
  const ink = inkOn(color)
  const out: Array<PosterMark> = [
    box(0, from, WIDTH, end - from, color),
    words({
      text: leg.name,
      x: EDGE,
      y: from + 128,
      size: 96,
      weight: 800,
      color: ink,
    }),
    words({
      text: leg.detail,
      x: EDGE,
      y: from + 220,
      size: 74,
      weight: 500,
      color: ink,
    }),
  ]
  if (leg.figure)
    out.push(
      words({
        text: leg.figure,
        x: WIDTH - EDGE,
        y: to - 72,
        size: isWord(leg.figure) ? 150 : 330,
        weight: 800,
        color: ink,
        align: 'right',
        tracking: 0,
      }),
    )
  return out
}

/** A Combo: a row a Leg, each Team's together in its color. */
function rows(
  legs: ReadonlyArray<PosterLeg>,
  from: number,
  to: number,
  end: number,
): Array<PosterMark> {
  const byTeam = new Map<string, Array<PosterLeg>>()
  legs.forEach((l, i) => {
    const key = l.team?.id ?? (l.team === null ? 'none' : String(i))
    byTeam.set(key, [...(byTeam.get(key) ?? []), l])
  })
  const all = [...byTeam.values()].flat()
  const shown = all.length > ROWS ? all.slice(0, ROWS - 1) : all
  const rest = all.length - shown.length
  const count = shown.length + (rest ? 1 : 0)
  const tall = (to - from) / count
  // Two Legs don't need giant rows; six still have to read when it's small.
  const scale = Math.min(1.5, tall / 150)
  const out: Array<PosterMark> = []
  const one = (i: number, color: string, before: string | null) => {
    const y = Math.round(from + i * tall)
    const last = i === count - 1
    out.push(
      box(
        0,
        y,
        WIDTH,
        (last ? end : Math.round(from + (i + 1) * tall)) - y,
        color,
      ),
    )
    if (before === color)
      out.push(box(EDGE, y - 1, INNER, 3, `${inkOn(color)}55`))
    return y + tall / 2
  }
  let before: string | null = null
  let team: TeamRef | null = null
  shown.forEach((leg, i) => {
    let color = wash(leg.team)
    if (leg.team && leg.team.id === team?.id) color = before ?? color
    // Two Teams in the same blue: the second takes its other color.
    else if (color === before && leg.team?.colors)
      color = washColor(
        {
          primary: leg.team.colors.secondary,
          secondary: leg.team.colors.primary,
        },
        'dark',
      )
    team = leg.team
    const ink = inkOn(color)
    const middle = one(i, color, before)
    before = color
    const figure = Math.round(
      (leg.figure && isWord(leg.figure) ? 60 : 104) * scale,
    )
    const wide = leg.figure ? Math.min(460, roughly(leg.figure, figure)) : 0
    const room = INNER - (wide ? wide + 36 : 0)
    const two = leg.detail !== ''
    out.push(
      words({
        text: leg.name,
        x: EDGE,
        y: middle + (two ? -6 * scale : 19 * scale),
        size: Math.round(54 * scale),
        weight: 750,
        color: ink,
        maxWidth: room,
      }),
    )
    if (two)
      out.push(
        words({
          text: leg.detail,
          x: EDGE,
          y: middle + 46 * scale,
          size: Math.round(46 * scale),
          weight: 500,
          color: ink,
          maxWidth: room,
        }),
      )
    if (leg.figure)
      out.push(
        words({
          text: leg.figure,
          x: WIDTH - EDGE,
          y: middle,
          size: figure,
          weight: 800,
          color: ink,
          align: 'right',
          tracking: 0,
          maxWidth: wide,
          middle: true,
        }),
      )
  })
  if (rest) {
    const middle = one(count - 1, PLAIN, before)
    out.push(
      words({
        text: `+${rest} more`,
        x: EDGE,
        y: middle,
        size: Math.round(54 * scale),
        middle: true,
      }),
    )
  }
  return out
}

/**
 * A Prediction's image: as a post and as a story, with its amounts and
 * without. Null when there's nothing to share. `date` is the day it was won
 * or cashed out.
 */
export function postersOf(p: Won, date: string): Posters | null {
  const sale = cashedOut(p)
  const w = sale ?? winnings(p)
  if (!w || p.legs.length === 0) return null
  if (!sale && p.legs.some((l) => l.status !== 'won')) return null
  const legs = p.legs.map(sale ? standingLeg : posterLeg)
  const out = sale && (sale.all ? 'Cashed out' : 'Partly cashed out')
  const money = amounts(w)
  const x = multiplier(w)
  const chance = p.entryChance === null ? null : Math.round(p.entryChance * 100)
  const shown: Said = {
    date,
    label: 'Profit',
    note: out ?? '',
    hero: money.profit,
    left: `${money.paid} → ${money.payout}`,
    right: x,
    tone: GAIN,
  }
  const hidden: Said = {
    date,
    label:
      out ??
      (legs.length > 1 ? `Won ${legs.length} for ${legs.length}` : 'Won'),
    note: '',
    hero: x,
    left:
      chance === null ? '' : `Got in at ${chance < 1 ? 'under 1' : chance}%`,
    right: '',
    tone: INK,
  }
  return {
    post: draw(shown, legs, 'post'),
    story: draw(shown, legs, 'story'),
    hiddenPost: draw(hidden, legs, 'post'),
    hiddenStory: draw(hidden, legs, 'story'),
  }
}
