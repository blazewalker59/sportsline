import { describe, expect, it } from 'vitest'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/vitest'
import type { FantasyFacts, GameFacts } from '@/lib/liveActivity/format'
import {
  DEFAULT_ACCENT,
  clip,
  fantasyCard,
  gameCard,
  gameProgress,
  gameStatus,
  isClutch,
  parseSegment,
  stakeLine,
  teamAccent,
} from '@/lib/liveActivity/format'
import { LIMITS } from '@/lib/liveActivity/hark'
import { ordinal } from '@/lib/sources/mlb/parse'

const NOW = Date.parse('2026-12-06T20:00:00Z')

function game(overrides: Partial<GameFacts> = {}): GameFacts {
  return {
    id: 'g1',
    league: 'nfl',
    status: 'live',
    score: { away: 20, home: 24 },
    segmentLabel: 'Q4 1:42',
    away: {
      abbreviation: 'KC',
      colors: { primary: '#e31837', secondary: '#ffb81c' },
    },
    home: {
      abbreviation: 'DEN',
      colors: { primary: '#fb4f14', secondary: '#002244' },
    },
    situationLine: '3rd & 4 at KC 38',
    ...overrides,
  }
}

describe('clip', () => {
  it('leaves short text alone and collapses whitespace', () => {
    expect(clip('  KC   @ DEN ', 80)).toBe('KC @ DEN')
  })

  it('cuts to the limit with an ellipsis', () => {
    const out = clip('x'.repeat(100), 60)
    expect(out).toHaveLength(60)
    expect(out.endsWith('…')).toBe(true)
  })

  it('never splits a surrogate pair and stays within UTF-16 length', () => {
    const out = clip('🏈'.repeat(50), 61)
    expect(out.length).toBeLessThanOrEqual(61)
    expect(out).toBe(`${'🏈'.repeat(30)}…`)
  })
})

describe('parseSegment', () => {
  // Every League's clock labels, as a rule: a period token and a clock
  // (or an inning), from small ranges so overtimes and 0:00 come up.
  const nth = (n: number) => ordinal(n)
  propTest(
    'reads any period and clock, overtimes past regulation',
    property(
      gen.constantFrom(
        'nfl' as const,
        'nba' as const,
        'cbb' as const,
        'nhl' as const,
      ),
      gen.int({ min: 1, max: 6 }),
      gen.int({ min: 0, max: 15 }),
      gen.int({ min: 0, max: 59 }),
      (league, p, m, sec, cx) => {
        const periods = { nfl: 4, nba: 4, cbb: 2, nhl: 3 }[league]
        const ot = p > periods ? p - periods : 0
        const token = ot
          ? `${ot > 1 ? ot : ''}OT`
          : league === 'cbb'
            ? `H${p}`
            : league === 'nhl'
              ? nth(p)
              : `Q${p}`
        const label = `${token} ${m}:${String(sec).padStart(2, '0')}`
        cx.collect(ot ? 'overtime' : 'regulation')
        expect(parseSegment(league, label), label).toMatchObject({
          period: p,
          clockSec: m * 60 + sec,
          between: false,
        })
      },
    ),
  )

  propTest(
    'reads any half-inning',
    property(
      gen.constantFrom('Top', 'Bot', 'Mid', 'End'),
      gen.int({ min: 1, max: 12 }),
      (half, inning, cx) => {
        cx.collect(half)
        expect(
          parseSegment('mlb', `${half} ${nth(inning)}`),
          half,
        ).toMatchObject({
          period: inning,
          bottom: half === 'Bot' || half === 'End',
          between: half === 'Mid' || half === 'End',
        })
      },
    ),
  )

  it.each([
    ['nfl', 'Halftime', { period: 2, clockSec: 0, between: true }],
    ['nba', 'Q3 0:45.3', { period: 3, clockSec: 45 }],
    ['nba', 'Q4 12.4', { period: 4, clockSec: 12 }],
    ['nhl', 'End of 2nd', { period: 2, clockSec: 0, between: true }],
  ] as const)('%s "%s"', (league, label, expected) => {
    expect(parseSegment(league, label)).toMatchObject(expected)
  })

  it('knows nothing from nothing', () => {
    expect(parseSegment('nfl', null).period).toBe(0)
    expect(parseSegment('nfl', 'Kickoff').period).toBe(0)
  })
})

describe('gameProgress', () => {
  it('runs 0 to 1 across regulation', () => {
    expect(gameProgress('nfl', 'scheduled', null)).toBe(0)
    expect(gameProgress('nfl', 'live', 'Q1 15:00')).toBe(0)
    expect(gameProgress('nfl', 'live', 'Halftime')).toBe(0.5)
    expect(gameProgress('nfl', 'live', 'Q4 0:00')).toBe(0.99)
    expect(gameProgress('nfl', 'final', 'Q4 0:00')).toBe(1)
  })

  it('counts half-innings in MLB', () => {
    expect(gameProgress('mlb', 'live', 'Top 1st')).toBe(0)
    expect(gameProgress('mlb', 'live', 'Bot 5th')).toBe(0.5)
  })

  it('stays under 1 in overtime and is null when the label is unreadable', () => {
    expect(gameProgress('nhl', 'live', 'OT 3:00')).toBe(0.99)
    expect(gameProgress('nba', 'live', 'Tip-off')).toBeNull()
  })
})

describe('isClutch', () => {
  it('is late and close, per League', () => {
    expect(isClutch('nfl', 'live', 'Q4 1:42', { away: 20, home: 24 })).toBe(
      true,
    )
    expect(isClutch('nfl', 'live', 'Q4 6:00', { away: 20, home: 24 })).toBe(
      false,
    )
    expect(isClutch('nfl', 'live', 'Q4 1:42', { away: 10, home: 24 })).toBe(
      false,
    )
    expect(isClutch('nba', 'live', 'Q4 2:00', { away: 100, home: 106 })).toBe(
      false,
    )
    expect(isClutch('nba', 'live', 'OT 2:00', { away: 100, home: 104 })).toBe(
      true,
    )
    expect(isClutch('nhl', 'live', '3rd 4:00', { away: 2, home: 3 })).toBe(true)
    expect(isClutch('nhl', 'live', 'End of 3rd', { away: 2, home: 3 })).toBe(
      false,
    )
    expect(isClutch('mlb', 'live', 'Top 9th', { away: 2, home: 4 })).toBe(true)
    expect(isClutch('mlb', 'live', 'Top 8th', { away: 2, home: 4 })).toBe(false)
    expect(isClutch('nfl', 'final', 'Q4 0:00', { away: 20, home: 24 })).toBe(
      false,
    )
  })
})

describe('teamAccent', () => {
  it('upper-cases a usable primary', () => {
    expect(teamAccent({ primary: '#e31837', secondary: '#ffffff' })).toBe(
      '#E31837',
    )
  })

  it('uses the secondary when the primary would vanish on a dark screen', () => {
    expect(teamAccent({ primary: '#000000', secondary: '#ffcd00' })).toBe(
      '#FFCD00',
    )
  })

  it('falls back to Hark’s default', () => {
    expect(teamAccent(null)).toBe(DEFAULT_ACCENT)
    expect(teamAccent({ primary: 'red', secondary: '#000' })).toBe(
      DEFAULT_ACCENT,
    )
  })
})

describe('gameCard', () => {
  it('says the score, the clock and the stake', () => {
    const card = gameCard(
      game(),
      {
        predictions: [{ title: 'Chiefs to win', chance: 0.64 }],
        starters: [{ name: 'Kelce', points: 10.8 }],
      },
      null,
      'hero',
      NOW,
    )
    expect(card.content).toEqual({
      title: 'KC @ DEN',
      status: 'KC 20 – 24 DEN · Q4 1:42',
      detail: 'Chiefs to win: 64% · Kelce +10.8 fantasy',
      progress: 0.97,
      symbol: 'warning',
      accentColor: '#FB4F14',
      style: 'hero',
    })
    expect(card.end).toBeNull()
  })

  it('leads with a fresh Play, then forgets it', () => {
    const play = {
      id: 'p1',
      headline: 'Touchdown',
      text: 'Mahomes to Kelce, 12 yds',
      at: NOW - 60_000,
    }
    expect(gameCard(game(), null, play, 'hero', NOW).content.detail).toBe(
      'Touchdown: Mahomes to Kelce, 12 yds',
    )
    const stale = gameCard(game(), null, play, 'hero', NOW + 5 * 60_000)
    expect(stale.content.detail).toBe('3rd & 4 at KC 38')
  })

  it('treats the clock as minor and the score, period and Play as major', () => {
    const a = gameCard(game(), null, null, 'hero', NOW)
    const clock = gameCard(
      game({ segmentLabel: 'Q4 1:30' }),
      null,
      null,
      'hero',
      NOW,
    )
    const score = gameCard(
      game({ score: { away: 27, home: 24 } }),
      null,
      null,
      'hero',
      NOW,
    )
    expect(clock.major).toBe(a.major)
    expect(clock.minor).not.toBe(a.minor)
    expect(score.major).not.toBe(a.major)
  })

  it('ends a Final with its status and symbol sent explicitly', () => {
    const card = gameCard(
      game({
        status: 'final',
        score: { away: 27, home: 24 },
        segmentLabel: null,
      }),
      null,
      null,
      'hero',
      NOW,
    )
    expect(card.end).toMatchObject({
      status: 'Final: KC 27 – 24 DEN',
      symbol: 'success',
      progress: 1,
      dismissAfterSeconds: 900,
      accentColor: '#E31837',
    })
  })

  it('keeps every field within Hark’s limits', () => {
    const long = 'Z'.repeat(70)
    const card = gameCard(
      game({
        away: { abbreviation: long, colors: null },
        home: { abbreviation: long, colors: null },
        segmentLabel: 'Q4 1:42 and a very long label from somewhere',
      }),
      {
        predictions: Array.from({ length: 12 }, (_, i) => ({
          title: `A long Prediction title number ${i}`,
          chance: 0.5,
        })),
        starters: [],
      },
      { id: 'p', headline: 'Touchdown', text: 'x'.repeat(300), at: NOW },
      'hero',
      NOW,
    )
    expect(card.content.title.length).toBeLessThanOrEqual(LIMITS.title)
    expect(card.content.status.length).toBeLessThanOrEqual(LIMITS.status)
    expect(card.content.detail!.length).toBeLessThanOrEqual(LIMITS.detail)
  })

  it('drops the clock before cutting the score', () => {
    const g = game({
      away: { abbreviation: 'Louisiana-Monroe', colors: null },
      home: { abbreviation: 'Appalachian St', colors: null },
      segmentLabel: 'Q4 1:42 (two-minute warning)',
    })
    const status = gameStatus(g)
    expect(status).toBe('Louisiana-Monroe 20 – 24 Appalachian St · Q4')
    expect(status.length).toBeLessThanOrEqual(LIMITS.status)
  })
})

describe('stakeLine', () => {
  it('reads nothing as nothing', () => {
    expect(stakeLine(null)).toBeNull()
    expect(stakeLine({ predictions: [], starters: [] })).toBeNull()
  })

  it('shows a Prediction without a price by its title', () => {
    expect(
      stakeLine({
        predictions: [{ title: 'Over 47.5', chance: null }],
        starters: [],
      }),
    ).toBe('Over 47.5')
  })
})

describe('fantasyCard', () => {
  const facts = (overrides: Partial<FantasyFacts> = {}): FantasyFacts => ({
    leagueRowId: 'l1',
    leagueName: 'Flex Gods',
    categories: false,
    mine: { score: 83.34, projected: 121.4 },
    opponent: { score: 114.2, projected: 118 },
    starters: { inPlay: 5, toGo: 1, done: 12 },
    ...overrides,
  })

  it('shows both scores, who’s playing and projections', () => {
    const card = fantasyCard(facts(), 'hero')
    expect(card.content).toMatchObject({
      title: 'Flex Gods',
      status: 'You 83.3 – 114.2 Opp',
      detail: '5 in play · 1 to go · proj 121.4–118.0',
      symbol: 'build',
      accentColor: '#FF453A',
    })
    expect(card.content.progress).toBe(0.81)
    expect(card.end).toBeNull()
  })

  it('counts Categories in a category league', () => {
    const card = fantasyCard(
      facts({
        categories: true,
        mine: { score: 6, projected: null },
        opponent: { score: 4, projected: null },
      }),
      'hero',
    )
    expect(card.content.status).toBe('You 6 – 4 Opp')
    expect(card.content.accentColor).toBe('#30D158')
  })

  it('ends once nobody is left to play today', () => {
    const card = fantasyCard(
      facts({ starters: { inPlay: 0, toGo: 0, done: 18 } }),
      'hero',
    )
    expect(card.end).toMatchObject({
      status: 'You 83.3 – 114.2 Opp',
      symbol: 'success',
    })
    expect(card.content.detail).toContain('Done for today')
  })

  it('makes points minor and Games starting or ending major', () => {
    const a = fantasyCard(facts(), 'hero')
    const points = fantasyCard(
      facts({ mine: { score: 90, projected: 121.4 } }),
      'hero',
    )
    const started = fantasyCard(
      facts({ starters: { inPlay: 6, toGo: 0, done: 12 } }),
      'hero',
    )
    expect(points.major).toBe(a.major)
    expect(started.major).not.toBe(a.major)
  })
})
