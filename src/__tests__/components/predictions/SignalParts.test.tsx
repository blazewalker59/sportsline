import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { PredictionView } from '@/lib/kalshi/predictionViews'
import {
  LegDots,
  arrowOf,
  legGlyph,
  legPending,
  legWords,
  priceAge,
  toneOf,
} from '@/components/predictions/PredictionParts'
import { dayChange } from '@/components/predictions/PredictionPortfolio'

const prediction = (over: Partial<PredictionView>): PredictionView => ({
  id: 'p1',
  kind: 'single',
  side: 'yes',
  title: 'Chiefs to win',
  contracts: 100,
  cost: 52,
  status: 'open',
  result: null,
  payout: null,
  pnl: null,
  openedAt: '2026-11-26T00:00:00Z',
  settledAt: null,
  chance: 0.62,
  entryChance: 0.52,
  value: 61,
  history: [],
  legs: [],
  ...over,
})

describe('Signal parts for Predictions', () => {
  it('tones money positive or negative, never the live orange', () => {
    expect(toneOf(3.4)).toBe('text-positive')
    expect(toneOf(-1.1)).toBe('text-negative')
    expect(toneOf(0)).toBe('text-muted')
    expect(arrowOf(3.4)).toBe('▲')
    expect(arrowOf(-1.1)).toBe('▼')
  })

  it('says how old a price is only once it’s old', () => {
    const now = Date.parse('2026-10-17T20:00:00Z')
    const age = (minutes: number) =>
      priceAge(
        { pricedAt: new Date(now - minutes * 60_000).toISOString() },
        now,
      )
    expect([age(0), age(4.9)]).toEqual([null, null])
    expect([age(5), age(59), age(60), age(180), age(60 * 72)]).toEqual([
      '5m ago',
      '59m ago',
      '1h ago',
      '3h ago',
      '3d ago',
    ])
    expect(priceAge({}, now)).toBeNull()
    // No client clock yet.
    expect(priceAge({ pricedAt: '2026-10-01T00:00:00Z' }, null)).toBeNull()
  })

  it('draws Legs as glyphs: ● won, ◐ to play, ○ lost, – between', () => {
    const legs = [
      { status: 'won' },
      { status: 'pending' },
      { status: 'lost' },
      { status: 'pending', settled: 'between' },
    ] as const
    expect(legs.map(legGlyph)).toEqual(['●', '◐', '○', '–'])
    expect(legs.map(legWords)).toEqual([
      'Hit',
      'To play',
      'Missed',
      'Settled in between',
    ])
    expect(legs.map(legPending)).toEqual([false, true, false, false])
    const html = renderToStaticMarkup(
      <LegDots
        legs={(['won', 'pending', 'lost'] as const).map((status) => ({
          title: 'Leg',
          side: 'yes',
          chance: 0.5,
          status,
          game: null,
          playerId: null,
          playerName: null,
          teamId: null,
          progress: null,
        }))}
      />,
    )
    expect(html).toContain('●')
    expect(html).toContain('◐')
    expect(html).toContain('○')
  })

  it('moves the portfolio over the day by the Odds history, a contract paying $1', () => {
    expect(
      dayChange([
        prediction({ history: [{ at: '2026-11-26T00:00', chance: 0.5 }] }),
        prediction({
          contracts: 50,
          chance: 0.2,
          history: [{ at: '2026-11-26T00:00', chance: 0.3 }],
        }),
      ]),
    ).toBeCloseTo(100 * 0.12 - 50 * 0.1)
    expect(dayChange([prediction({})])).toBeNull()
  })
})
