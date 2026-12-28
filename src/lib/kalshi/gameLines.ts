/**
 * A Game on Kalshi: its page, and what each side of its winner, main spread
 * and main total costs now. Pure.
 */

import { teamMatches } from './match'
import type { z } from 'zod'
import type { KalshiMarket } from './client'
import type { gameKalshiSchema } from '@/lib/api/schemas'
import type { League } from '@/lib/model/types'
import { kalshiEventUrl } from '@/lib/sharp/view'
import { dayOf, zonedParts } from '@/lib/time/format'

export type GameKalshi = z.output<typeof gameKalshiSchema>

/** Each League's name in Kalshi's series tickers. */
const LEAGUE: Record<League, string> = {
  nfl: 'NFL',
  nba: 'NBA',
  mlb: 'MLB',
  nhl: 'NHL',
  cfb: 'NCAAF',
  cbb: 'NCAAMB',
}

export const winnerSeries = (league: League) => `KX${LEAGUE[league]}GAME`

export interface KalshiEvent {
  event_ticker: string
  /** "New York R vs St. Louis" */
  title?: string
  /** "NYR vs STL (Dec 27)" */
  sub_title?: string
}

interface Team {
  name: string
  abbreviation: string
}
export interface LinesGame {
  startsAt: string
  awayTeam: Team
  homeTeam: Team
}

/** A Game's winner event, and which of its codes is whose. */
export interface FoundEvent {
  ticker: string
  title: string
  away: string
  home: string
}

const MONTHS = 'JANFEBMARAPRMAYJUNJULAUGSEPOCTNOVDEC'

/** The event's day in New York, and its start there when it says ("1905"). */
function dateOf(
  ticker: string,
): { day: string; minutes: number | null } | null {
  const m = /-(\d{2})([A-Z]{3})(\d{2})(\d{4})?[A-Z]/.exec(ticker)
  if (!m) return null
  const month = MONTHS.indexOf(m[2]) / 3 + 1
  if (!Number.isInteger(month) || month < 1) return null
  const time = m.at(4)
  return {
    day: `20${m[1]}-${String(month).padStart(2, '0')}-${m[3]}`,
    minutes: time
      ? Number(time.slice(0, 2)) * 60 + Number(time.slice(2))
      : null,
  }
}

const split = (s: string | undefined) =>
  (s ?? '')
    .replace(/\s*\([^()]*\d\)\s*$/, '')
    .replace(/:.*$/, '')
    .split(/\s+(?:vs\.?|at|@)\s+/i)
    .map((x) => x.trim())

/**
 * The Game's event: the one on its day (in New York) that names both Teams,
 * by code or by name. A doubleheader's is the one nearest its start. None
 * when it isn't clear: the wrong Game's prices are worse than no prices.
 */
export function findGameEvent(
  events: ReadonlyArray<KalshiEvent>,
  game: LinesGame,
): FoundEvent | null {
  const zone = 'America/New_York'
  const day = dayOf(game.startsAt, zone)
  const at = zonedParts(game.startsAt, zone)
  const found = events.flatMap((e) => {
    const date = dateOf(e.event_ticker)
    if (date?.day !== day) return []
    const names = split(e.title)
    const codes = split(e.sub_title)
    if (names.length !== 2 || codes.length !== 2) return []
    const is = (i: number, t: Team) =>
      codes[i].toUpperCase() === t.abbreviation.toUpperCase() ||
      teamMatches(`${names[i]}|`, t.name)
    const either = (a: number, h: number) =>
      is(a, game.awayTeam) && is(h, game.homeTeam)
    const straight = either(0, 1)
    const swapped = either(1, 0)
    if (straight === swapped) return []
    const [away, home] = straight ? codes : [codes[1], codes[0]]
    return [
      {
        off:
          date.minutes === null
            ? 0
            : Math.abs(date.minutes - at.hour * 60 - at.minute),
        event: {
          ticker: e.event_ticker,
          title: names.join(' vs '),
          away,
          home,
        },
      },
    ]
  })
  found.sort((a, b) => a.off - b.off)
  if (found.length > 1 && found[0].off === found[1].off) return null
  return found.at(0)?.event ?? null
}

/** The three events of a Game: its winner's, spread's and total's. */
export const eventTickers = (winner: string) =>
  (['GAME', 'SPREAD', 'TOTAL'] as const).map((kind) =>
    winner.replace(/GAME-/, `${kind}-`),
  )

/** The most between a price to buy and to sell for it to be a real one. */
const WIDEST = 0.1

/** What YES and NO each cost; null when nobody's really offering both. */
function prices(m: KalshiMarket): { yes: number; no: number } | null {
  const ask = Number(m.yes_ask_dollars ?? NaN)
  const bid = Number(m.yes_bid_dollars ?? NaN)
  if (!(bid > 0 && ask < 1 && ask - bid <= WIDEST + 1e-9)) return null
  const cents = (n: number) => Math.round(n * 1e4) / 1e4
  return { yes: cents(ask), no: cents(1 - bid) }
}

/** The line nearest even: the main one of a ladder. */
function mainLine(markets: ReadonlyArray<KalshiMarket>) {
  return markets
    .flatMap((m) => {
      const p = prices(m)
      return p && typeof m.floor_strike === 'number'
        ? [{ m, p, line: m.floor_strike }]
        : []
    })
    .sort((a, b) => Math.abs(a.p.yes - a.p.no) - Math.abs(b.p.yes - b.p.no))
    .at(0)
}

/** "KXNBASPREAD-26DEC27BKNNYK-NYK37" → "NYK". */
const codeOf = (ticker: string) =>
  (ticker.split('-').at(2) ?? '').replace(/\d+$/, '')

export function gameLines(
  event: FoundEvent,
  markets: {
    winner: ReadonlyArray<KalshiMarket>
    spread: ReadonlyArray<KalshiMarket>
    total: ReadonlyArray<KalshiMarket>
  },
): GameKalshi {
  const winner = (code: string) => {
    const m = markets.winner.find((x) => codeOf(x.ticker) === code)
    return (m && prices(m)?.yes) ?? null
  }
  const [away, home] = [winner(event.away), winner(event.home)]
  const s = mainLine(
    markets.spread.filter((m) =>
      [event.away, event.home].includes(codeOf(m.ticker)),
    ),
  )
  const t = mainLine(markets.total)
  // YES is "wins by over": that side gives the points, the other gets them.
  const gives = s && { line: -s.line, price: s.p.yes }
  const gets = s && { line: s.line, price: s.p.no }
  const homeGives = s && codeOf(s.m.ticker) === event.home
  return {
    url: kalshiEventUrl(event.ticker, event.title),
    winner: away !== null && home !== null ? { away, home } : null,
    spread:
      gives && gets
        ? homeGives
          ? { away: gets, home: gives }
          : { away: gives, home: gets }
        : null,
    total: t ? { line: t.line, over: t.p.yes, under: t.p.no } : null,
  }
}
