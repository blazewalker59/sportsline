import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import type { GameSummary, TimelineItem } from '@/lib/model/timeline'
import {
  bubbleFill,
  bubbleTints,
  buildChat,
  contrast,
  fieldFill,
  fillEdges,
  inkBase,
  nameColors,
  notableLead,
  scoringHeadline,
  textOn,
  typingFor,
} from '@/lib/timeline/chat'

function item(id: string, overrides: Partial<TimelineItem> = {}): TimelineItem {
  return {
    id,
    gameId: 'g1',
    league: 'nfl',
    sportsDay: '2026-10-01',
    kind: 'play',
    side: 'home',
    sequence: 1,
    occurredAt: '2026-10-02T03:00:00Z',
    segmentLabel: 'Q4 1:00',
    score: { away: 24, home: 24 },
    awayTeam: { id: 'a', abbreviation: 'PIT', logoUrl: null },
    homeTeam: { id: 'h', abbreviation: 'CLE', logoUrl: null },
    description: id,
    playType: 'Rush',
    significance: 'routine',
    milestone: null,
    status: 'active',
    revisedAt: null,
    overturnOf: null,
    headline: null,
    summary: null,
    players: [],
    detail: null,
    ...overrides,
  }
}

describe('buildChat', () => {
  it('clusters consecutive Plays by the same team in the same Game', () => {
    const chat = buildChat(
      [
        item('a1', { side: 'away' }),
        item('h1'),
        item('h2'),
        item('o1', { gameId: 'g2' }),
        item('h3'),
      ],
      { fold: false },
    )
    expect(
      chat.map((e) =>
        e.type === 'cluster'
          ? `${e.gameId}:${e.side}:${e.bubbles.length}`
          : 'notice',
      ),
    ).toEqual(['g1:away:1', 'g1:home:2', 'g2:home:1', 'g1:home:1'])
  })

  it('makes Milestones and side-less Plays notices that break clusters', () => {
    const chat = buildChat(
      [
        item('h1'),
        item('m', { kind: 'milestone', side: null, significance: null }),
        item('h2'),
        item('sub', { side: null }),
      ],
      { fold: false },
    )
    expect(chat.map((e) => e.type)).toEqual([
      'cluster',
      'notice',
      'cluster',
      'notice',
    ])
  })

  it('folds runs of Routine Plays, keeping Scoring and Notable ones visible', () => {
    const [cluster] = buildChat(
      [
        item('r1'),
        item('r2'),
        item('r3'),
        item('n1', { significance: 'notable' }),
        item('r4'),
        item('s1', { significance: 'scoring' }),
      ],
      { fold: true },
    )
    if (cluster.type !== 'cluster') throw new Error('expected a cluster')
    expect(
      cluster.bubbles.map((b) =>
        b.type === 'fold' ? `fold:${b.items.length}` : b.item.id,
      ),
    ).toEqual(['fold:3', 'n1', 'r4', 's1'])
  })
})

describe('headlines', () => {
  it('names Scoring Plays per League', () => {
    expect(scoringHeadline(item('x', { playType: 'Passing Touchdown' }))).toBe(
      'Touchdown',
    )
    expect(scoringHeadline(item('x', { playType: 'Field Goal Good' }))).toBe(
      'Field goal',
    )
    expect(
      scoringHeadline(item('x', { league: 'mlb', playType: 'home_run' })),
    ).toBe('Home run')
    expect(
      scoringHeadline(item('x', { league: 'mlb', playType: 'single' })),
    ).toBe('RBI single')
    expect(
      scoringHeadline(
        item('x', {
          league: 'nhl',
          playType: 'goal',
          detail: { league: 'nhl', strength: 'power play' },
        }),
      ),
    ).toBe('Power-play goal')
    expect(scoringHeadline(item('x', { kind: 'overturn' }))).toBe('Overturned')
  })

  it('gives Notable Plays a short lead', () => {
    expect(
      notableLead(item('x', { significance: 'notable', playType: 'Sack' })),
    ).toBe('Sack')
    expect(
      notableLead(
        item('x', {
          significance: 'notable',
          playType: 'Pass Reception',
          detail: { league: 'nfl', yards: 36 },
        }),
      ),
    ).toBe('36 yards')
    expect(
      notableLead(item('x', { significance: 'routine', playType: 'Sack' })),
    ).toBeNull()
  })
})

describe('typingFor', () => {
  const base: GameSummary = {
    id: 'g1',
    league: 'nfl',
    sportsDay: '2026-10-01',
    status: 'live',
    startsAt: '',
    awayTeam: { id: 'a', abbreviation: 'PIT', logoUrl: null, name: 'Steelers' },
    homeTeam: { id: 'h', abbreviation: 'CLE', logoUrl: null, name: 'Browns' },
    score: { away: 24, home: 24 },
    situation: {
      segmentLabel: 'Q4 0:19',
      detail: {
        league: 'nfl',
        downDistance: '3rd & 8 at PIT 38',
        possession: 'CLE',
      },
    },
  }

  it('has the team with the ball typing in football', () => {
    expect(typingFor(base)).toEqual({
      gameId: 'g1',
      side: 'home',
      text: '3rd & 8 at PIT 38 · Q4 0:19',
    })
  })

  it('has the batting team typing in baseball', () => {
    const t = typingFor({
      ...base,
      league: 'mlb',
      situation: {
        segmentLabel: 'Bot 4th',
        detail: {
          league: 'mlb',
          outs: 1,
          onFirst: true,
          batter: 'Drake Baldwin',
        },
      },
    })
    expect(t).toEqual({
      gameId: 'g1',
      side: 'home',
      text: 'Bot 4th · 1 out · on 1st · Drake Baldwin up',
    })
  })

  it('is silent for Games that are not live', () => {
    expect(typingFor({ ...base, status: 'final' })).toBeNull()
  })
})

describe('textOn', () => {
  it('picks readable text for a team color', () => {
    expect(textOn('#ffb612')).toBe('#111318')
    expect(textOn('#041e42')).toBe('#ffffff')
  })
})

describe('bubbleTints', () => {
  it("uses the team's primary in both themes, like a Scoring fill", () => {
    // Browns: brown primary, orange secondary.
    expect(bubbleTints({ primary: '#311d00', secondary: '#ff3c00' })).toEqual({
      light: '#311d00',
      dark: '#311d00',
    })
    expect(bubbleTints(null)).toBeNull()
  })
})

/** Every team's colors, as [league, name, primary, secondary]. */
const TEAMS = [
  ...readFileSync('src/lib/brand/teamColors.ts', 'utf8').matchAll(
    /'(\w+):([^']+)':\s*\[\s*'(#\w{6})',\s*'(#\w{6})',?\s*\]/g,
  ),
].map(([, league, name, primary, secondary]) => ({
  league,
  name,
  colors: { primary, secondary },
}))

describe('nameColors', () => {
  it('starts from the primary on light and the brighter color on dark', () => {
    // Steelers: black primary, gold secondary.
    const steelers = { primary: '#000000', secondary: '#ffb612' }
    expect(inkBase(steelers)).toEqual({ light: '#000000', dark: '#ffb612' })
    // Already readable: only pulled toward black and white.
    expect(nameColors(steelers)).toEqual({ light: '#000000', dark: '#ffcd5e' })
    expect(nameColors(null)).toBeNull()
  })

  it('reads on every bubble in its League, and on a card', () => {
    expect(TEAMS.length).toBeGreaterThan(250)
    const low: Array<string> = []
    for (const t of TEAMS) {
      const surfaces = TEAMS.filter((o) => o.league === t.league).map((o) =>
        bubbleFill(o.colors),
      )
      for (const on of [
        ...surfaces,
        { light: '#f0efea', dark: '#252525' },
        fieldFill(false),
        fieldFill(true),
      ])
        for (const quiet of [false, true]) {
          const ink = nameColors(t.colors, on, quiet)!
          for (const theme of ['light', 'dark'] as const)
            if (contrast(ink[theme], on[theme]) < 4.5)
              low.push(`${t.name} ${theme}`)
        }
    }
    expect(low).toEqual([])
  })
})

describe('fillEdges', () => {
  it('edges a fill only in the theme it would vanish in', () => {
    // Texans navy: lost on the dark page, fine on the light one.
    expect(fillEdges('#021018')).toEqual({
      light: null,
      dark: 'rgb(255 255 255 / 0.2)',
    })
    // A gold the light page swallows.
    expect(fillEdges('#ffc627').light).not.toBeNull()
    // A strong color stands out in both.
    expect(fillEdges('#c8102e')).toEqual({ light: null, dark: null })
  })
})
