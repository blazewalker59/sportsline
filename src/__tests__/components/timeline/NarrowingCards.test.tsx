// @vitest-environment happy-dom
/**
 * The board's narrowing cards (LiveBoard under Predictions and Fantasy):
 * each says what it is in full, the bar over the feed sums it up in one
 * line, and the cards are one roving group.
 */

import { cleanup, fireEvent, render, within } from '@testing-library/react'
import { afterEach, describe, expect, it, onTestFinished, vi } from 'vitest'
import {
  fantasyLeagueFixture,
  gameSummary,
  predictionFixture,
  team,
} from './fixtures'
import type { ScopePage } from '@/components/timeline/scopePages'
import type { PredictionView } from '@/lib/kalshi/predictionViews'
import type { FantasyLeagueView } from '@/lib/fantasy/server'
import { LiveBoard, NarrowedBar } from '@/components/timeline/LiveBoard'
import { narrowingSummary } from '@/components/timeline/NarrowingCards'

type Tiled = Exclude<ScopePage, { kind: 'all' }>

const day = '2026-12-06'
const nfl = gameSummary(
  {
    id: 'g_cin',
    league: 'nfl',
    awayTeam: team('CIN', 'Cincinnati Bengals'),
    homeTeam: team('CLE', 'Cleveland Browns'),
    score: { away: 13, home: 10 },
    situation: { segmentLabel: 'Q3 4:12' } as never,
  },
  day,
)

function single(): PredictionView {
  const p = predictionFixture(nfl)
  return {
    ...p,
    id: 'pred_single',
    title: 'Joe Burrow: 2+ passing touchdowns',
    contracts: 50,
    cost: 26,
    chance: 0.44,
    entryChance: 0.52,
    value: 22,
    legs: [
      {
        ...p.legs[0],
        title: 'Joe Burrow: 2+ passing touchdowns',
        teamId: nfl.awayTeam.id,
        progress: { current: 1, target: 2, label: 'pass td' },
      },
    ],
  }
}

function combo(): PredictionView {
  const p = predictionFixture(nfl)
  const leg = p.legs[0]
  return {
    ...p,
    id: 'pred_combo',
    kind: 'combo',
    title: 'Joe Burrow: 225+ passing yards + 1 more',
    contracts: 80,
    cost: 24,
    chance: 0.41,
    entryChance: 0.3,
    value: 32.8,
    legs: [
      {
        ...leg,
        title: 'Joe Burrow: 225+ passing yards',
        chance: 0.64,
        progress: { current: 180, target: 225, label: 'pass yds' },
      },
      { ...leg, title: 'Detroit wins', status: 'won', chance: 1 },
      { ...leg, title: 'Ja’Marr Chase: 75+ receiving yards', chance: 0.58 },
    ],
  }
}

function categories(): FantasyLeagueView {
  const l = fantasyLeagueFixture()
  const m = l.matchup!
  return {
    ...l,
    id: 'espn-cat',
    sport: 'basketball',
    name: 'Hoop Dreams',
    matchup: {
      ...m,
      sport: 'basketball',
      leagueName: 'Hoop Dreams',
      scoringType: 'H2H_CATEGORY',
      matchupPeriod: 7,
      mine: { ...m.mine, name: 'Tatum Tots', record: '31-20-3', score: 2 },
      opponent: { ...m.opponent!, name: 'Luka at Me Now', score: 1 },
      ties: 1,
      categories: [
        cat(1, 'FG', 'mine'),
        cat(2, 'REB', 'opponent'),
        cat(3, 'AST', 'tie'),
        cat(4, 'PTS', 'mine'),
      ],
    },
  }
}

function cat(
  statId: number,
  label: string,
  leader: 'mine' | 'opponent' | 'tie',
) {
  return { statId, label, reverse: false, mine: '1', opponent: '0', leader }
}

const page = {
  prediction: (p: PredictionView): Tiled => ({
    kind: 'prediction',
    id: p.id,
    prediction: p,
  }),
  matchup: (l: FantasyLeagueView): Tiled => ({
    kind: 'matchup',
    id: l.id,
    league: l,
  }),
}

function board(pages: Array<Tiled>, current = 'all') {
  const onPick = vi.fn()
  const r = render(
    <LiveBoard
      pages={pages}
      current={current}
      stakesOf={() => []}
      layout="grid"
      onLayout={() => {}}
      onPick={onPick}
      games={[nfl]}
    />,
  )
  return { ...r, onPick }
}

const cardFor = (key: string) =>
  document.querySelector<HTMLElement>(`[data-page="${key}"]`)!

afterEach(cleanup)

describe('Prediction cards', () => {
  it('a single: Game, title, odds and their move, worth, gain, payout, progress', () => {
    board([page.prediction(single())])
    const card = cardFor('prediction:pred_single')
    const text = card.textContent!
    expect(text).toContain('CIN @ CLE · Q3 4:12')
    expect(card.querySelector('[data-card-title]')!.className).toContain(
      'line-clamp-2',
    )
    expect(text).toContain('Joe Burrow: 2+ passing touchdowns')
    expect(text).toContain('44')
    expect(card.querySelector('[data-card-move]')!.textContent).toBe(
      '▼ 8from 52%',
    )
    expect(text).toContain('$22.00 of $50.00')
    expect(text).toContain('−$4.00')
    expect(card.querySelector('[data-card-progress]')!.textContent).toContain(
      '1 / 2 pass td',
    )
    expect(card.getAttribute('aria-label')).toMatch(
      /44% chance, from 52% at entry\. Worth \$22\.00 now, of a possible \$50\.00\. 1\/2 pass td\. CIN @ CLE/,
    )
  })

  it('a Leg settled in between says so, not that it’s to play', () => {
    const p = combo()
    p.legs[2] = { ...p.legs[2], settled: 'between', chance: 0.73 }
    board([page.prediction(p)])
    const leg = cardFor('prediction:pred_combo').querySelectorAll<HTMLElement>(
      '[data-leg]',
    )[2]
    expect(within(leg).getByRole('img').getAttribute('aria-label')).toBe(
      'Settled in between',
    )
    expect(leg.textContent).toContain('Settled 73%')
  })

  it('a combo lists its Legs compactly, with hit marks and progress', () => {
    board([page.prediction(combo())])
    const card = cardFor('prediction:pred_combo')
    expect(card.textContent).toContain('3 legs · 1 hit')
    const legs = card.querySelectorAll('[data-leg]')
    expect(legs).toHaveLength(3)
    expect(legs[1].getAttribute('data-status')).toBe('won')
    expect(
      within(legs[1] as HTMLElement)
        .getByRole('img')
        .getAttribute('aria-label'),
    ).toBe('Hit')
    expect(legs[1].textContent).toContain('Hit')
    expect(legs[0].textContent).toContain('180/225 pass yds')
    expect(legs[0].textContent).toContain('64%')
    expect(card.textContent).toContain('▲ 11')
    expect(card.textContent).toContain('+$8.80')
  })

  it('a combo past five Legs says how many more', () => {
    const p = combo()
    p.legs = Array.from({ length: 8 }, (_, i) => ({
      ...p.legs[0],
      title: `Leg ${i + 1}`,
      progress: null,
    }))
    board([page.prediction(p)])
    const card = cardFor('prediction:pred_combo')
    expect(card.querySelectorAll('[data-leg]')).toHaveLength(5)
    expect(card.textContent).toContain('+3 more legs')
    // On a phone (fewer shown) it says so in its own words.
    expect(card.textContent).toContain('+5 more legs')
  })
})

describe('Matchup cards', () => {
  it('a points league: the league, both teams, YOU, records, score, projection', () => {
    board([page.matchup(fantasyLeagueFixture())])
    const card = cardFor('matchup:espn-1')
    const league = card.querySelector('[data-card-league]')!
    expect(league.textContent).toContain('The League')
    expect(league.textContent).toContain('ESPN league · Week 10')
    const mine = card.querySelector('[data-side="mine"]')!
    expect(mine.textContent).toContain('Sam’s Squad')
    expect(mine.textContent).toContain('You · 7-3')
    expect(mine.textContent).toContain('88.4')
    expect(mine.hasAttribute('data-leads')).toBe(true)
    const theirs = card.querySelector('[data-side="opponent"]')!
    expect(theirs.textContent).toContain('Gridiron Gang')
    expect(theirs.hasAttribute('data-leads')).toBe(false)
    expect(within(card).getByRole('meter')).toBeTruthy()
    expect(card.textContent).toContain('Proj 110.0–104.0')
    expect(card.getAttribute('aria-label')).toMatch(
      /^The League league \(ESPN\)\. Your team Sam’s Squad 88\.4, Gridiron Gang 71\.2: leading/,
    )
  })

  it('a category league: a cell per category and the categories won', () => {
    board([page.matchup(categories())])
    const card = cardFor('matchup:espn-cat')
    const cells = card.querySelectorAll('[data-category-cells] > span')
    expect([...cells].map((c) => c.getAttribute('data-leader'))).toEqual([
      'mine',
      'opponent',
      'tie',
      'mine',
    ])
    expect(card.querySelector('[data-card-meta]')!.textContent).toContain(
      '2–1–1 categories',
    )
    expect(card.textContent).toContain('Matchup 7')
    expect(card.textContent).toContain('You · 31-20-3')
  })

  it('counts the Viewer’s Starters in play and to go, and lights up', () => {
    // The Games' own Sunday: only this week's Games are the Matchup's.
    vi.useFakeTimers({ toFake: ['Date'], now: new Date(`${day}T20:00:00Z`) })
    onTestFinished(() => void vi.useRealTimers())
    const l = fantasyLeagueFixture()
    const starter = (name: string, teamAbbrev: string) => ({
      espnId: name.length,
      name,
      slot: 'QB',
      slotId: 0,
      positionId: 1,
      starter: true,
      points: 0,
      projected: 0,
      proTeamId: 1,
      injury: null,
      teamAbbrev,
    })
    l.matchup!.mine.lineup = [
      starter('Joe Burrow', 'CIN'),
      starter('Josh Allen', 'BUF'),
    ] as never
    const later = gameSummary(
      {
        id: 'g_buf',
        league: 'nfl',
        status: 'scheduled',
        awayTeam: team('BUF', 'Buffalo Bills'),
        homeTeam: team('KC', 'Kansas City Chiefs'),
      },
      day,
    )
    render(
      <LiveBoard
        pages={[page.matchup(l)]}
        current="all"
        stakesOf={() => []}
        layout="grid"
        onLayout={() => {}}
        onPick={() => {}}
        games={[nfl, later]}
      />,
    )
    const card = cardFor('matchup:espn-1')
    expect(card.textContent).toContain('1 in play · 1 to go')
    expect(
      within(card).getByRole('img', { name: 'Starters in play' }),
    ).toBeTruthy()
  })
})

describe('the board of cards', () => {
  it('wraps into a grid from md and is a rail on a phone', () => {
    board([page.prediction(single()), page.prediction(combo())])
    const list = document.querySelector('[data-cards]')!
    // The shared rail (styles.css): sideways only, never dragged vertically.
    expect(list.className.split(' ')).toContain('rail')
    expect(list.className).not.toContain('overflow-x-auto')
    // Room for the cards' focus rings is padding, not overflow.
    expect(list.className).toMatch(/(^| )py-1( |$)/)
    expect(list.className).toMatch(/(^| )-my-1( |$)/)
    expect(list.className).toContain('md:grid')
    expect(list.className).toContain('auto-fill')
  })

  it('is one roving group: one tab stop, arrows move, Home and End', () => {
    const { onPick } = board(
      [
        page.prediction(single()),
        page.prediction(combo()),
        page.matchup(fantasyLeagueFixture()),
      ],
      'prediction:pred_combo',
    )
    const cards = [...document.querySelectorAll<HTMLElement>('[data-rove]')]
    // The chosen one is the group's tab stop.
    expect(cards.map((c) => c.tabIndex)).toEqual([-1, 0, -1])
    cards[1].focus()
    fireEvent.keyDown(cards[1], { key: 'ArrowRight' })
    expect(document.activeElement).toBe(cards[2])
    expect(cards.map((c) => c.tabIndex)).toEqual([-1, -1, 0])
    fireEvent.keyDown(cards[2], { key: 'Home' })
    expect(document.activeElement).toBe(cards[0])
    fireEvent.keyDown(cards[0], { key: 'End' })
    expect(document.activeElement).toBe(cards[2])
    fireEvent.keyDown(cards[2], { key: 'ArrowLeft' })
    expect(document.activeElement).toBe(cards[1])
    fireEvent.click(cards[1])
    expect(onPick).toHaveBeenCalledOnce()
  })
})

describe('the narrowed bar', () => {
  it('sums up what the feed shows in one line', () => {
    expect(narrowingSummary(page.prediction(single()), null)).toBe(
      'Joe Burrow: 2+ passing touchdowns · 1/2 pass td · 44% · worth $22.00',
    )
    expect(narrowingSummary(page.prediction(combo()), null)).toBe(
      'Joe Burrow: 225+ passing yards + 2 more · 1/3 legs hit · 41% · worth $32.80',
    )
    expect(narrowingSummary(page.matchup(fantasyLeagueFixture()), null)).toBe(
      'Sam’s Squad 88.4 – 71.2 Gridiron Gang · The League',
    )
    expect(
      narrowingSummary({ kind: 'game', id: nfl.id, game: nfl }, null),
    ).toBe('CIN @ CLE · 13–10 · Q3 4:12')
  })

  it('shows it, with Show all', () => {
    const onClear = vi.fn()
    const { getByRole } = render(
      <NarrowedBar page={page.prediction(single())} onClear={onClear} />,
    )
    const bar = getByRole('status')
    expect(bar.textContent).toContain(
      'Only Joe Burrow: 2+ passing touchdowns · 1/2 pass td · 44% · worth $22.00',
    )
    fireEvent.click(getByRole('button', { name: 'Show everything' }))
    expect(onClear).toHaveBeenCalledOnce()
  })
})
