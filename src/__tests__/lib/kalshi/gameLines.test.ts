import { describe, expect, it } from 'vitest'
import { findGameEvent, gameLines } from '@/lib/kalshi/gameLines'

const game = (
  startsAt: string,
  away: [string, string],
  home: [string, string],
) => ({
  startsAt,
  awayTeam: { abbreviation: away[0], name: away[1] },
  homeTeam: { abbreviation: home[0], name: home[1] },
})
const event = (event_ticker: string, title: string, sub_title: string) => ({
  event_ticker,
  title,
  sub_title,
})

describe('findGameEvent', () => {
  const NIGHT = '2026-12-28T00:00:00Z' // Dec 27, 7 PM in New York

  it('goes by code where the name is cut short, by name where the code differs', () => {
    const events = [
      event(
        'KXNHLGAME-26DEC27NYRTB',
        'New York R vs Tampa Bay',
        'NYR vs TB (Dec 27)',
      ),
    ]
    const nhl = game(
      NIGHT,
      ['NYR', 'New York Rangers'],
      ['TBL', 'Tampa Bay Lightning'],
    )
    expect(findGameEvent(events, nhl)).toEqual({
      ticker: 'KXNHLGAME-26DEC27NYRTB',
      title: 'New York R vs Tampa Bay',
      away: 'NYR',
      home: 'TB',
    })
    const islanders = game(
      NIGHT,
      ['NYI', 'New York Islanders'],
      ['TBL', 'Tampa Bay Lightning'],
    )
    expect(findGameEvent(events, islanders)).toBeNull()
  })

  it('reads the sides whichever way round Kalshi lists them', () => {
    const found = findGameEvent(
      [event('KXNBAGAME-26DEC27NYKBKN', 'New York vs Brooklyn', 'NYK vs BKN')],
      game(NIGHT, ['BKN', 'Brooklyn Nets'], ['NY', 'New York Knicks']),
    )
    expect(found).toMatchObject({ away: 'BKN', home: 'NYK' })
  })

  it('is on the Game’s own day in New York', () => {
    const events = ['26', '28'].map((d) =>
      event(`KXNBAGAME-26DEC${d}BKNNYK`, 'Brooklyn vs New York', 'BKN vs NYK'),
    )
    expect(
      findGameEvent(
        events,
        game(NIGHT, ['BKN', 'Brooklyn Nets'], ['NY', 'New York Knicks']),
      ),
    ).toBeNull()
  })

  it('tells a doubleheader’s games apart by their start', () => {
    const events = ['1305', '1905'].map((t) =>
      event(`KXMLBGAME-26JUL04${t}ATHTEX`, 'A’s vs Texas', 'ATH vs TEX'),
    )
    const mlb = (at: string) =>
      findGameEvent(
        events,
        game(at, ['ATH', 'Athletics'], ['TEX', 'Texas Rangers']),
      )?.ticker
    expect(mlb('2026-07-04T17:05:00Z')).toBe('KXMLBGAME-26JUL041305ATHTEX')
    expect(mlb('2026-07-04T23:10:00Z')).toBe('KXMLBGAME-26JUL041905ATHTEX')
  })
})

describe('gameLines', () => {
  const found = {
    ticker: 'KXNFLGAME-26DEC27JACDAL',
    title: 'Jacksonville vs Dallas',
    away: 'JAC',
    home: 'DAL',
  }
  const market = (
    end: string,
    bid: string,
    ask: string,
    floor_strike?: number,
  ) => ({
    ticker: `KX-26DEC27JACDAL-${end}`,
    event_ticker: '',
    yes_bid_dollars: bid,
    yes_ask_dollars: ask,
    floor_strike,
  })
  const winner = [
    market('DAL', '0.3900', '0.4000'),
    market('JAC', '0.6000', '0.6100'),
  ]

  it('has the line nearest even, and what each side of it costs', () => {
    expect(
      gameLines(found, {
        winner,
        spread: [
          market('JAC7', '0.3900', '0.4000', 6.5),
          market('JAC3', '0.5100', '0.5200', 2.5),
          market('DAL3', '0.3000', '0.3100', 2.5),
        ],
        total: [
          market('45', '0.5500', '0.5700', 44.5),
          market('48', '0.4900', '0.5000', 47.5),
        ],
      }),
    ).toEqual({
      url: 'https://kalshi.com/markets/kxnflgame/jacksonville-vs-dallas/KXNFLGAME-26DEC27JACDAL',
      winner: { away: 0.61, home: 0.4 },
      spread: {
        away: { line: -2.5, price: 0.52 },
        home: { line: 2.5, price: 0.49 },
      },
      total: { line: 47.5, over: 0.5, under: 0.51 },
    })
  })

  it('gives the points to the home side when it’s favored', () => {
    const { spread } = gameLines(found, {
      winner,
      spread: [market('DAL4', '0.5000', '0.5100', 3.5)],
      total: [],
    })
    expect(spread).toEqual({
      away: { line: 3.5, price: 0.5 },
      home: { line: -3.5, price: 0.51 },
    })
  })

  it('is a link alone when nobody’s really offering a price', () => {
    expect(
      gameLines(found, {
        winner: [market('DAL', '0.0000', '1.0000')],
        spread: [market('DAL4', '0.2000', '0.9000', 3.5)],
        total: [],
      }),
    ).toMatchObject({ winner: null, spread: null, total: null })
  })
})
