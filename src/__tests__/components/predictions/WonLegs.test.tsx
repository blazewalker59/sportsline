// @vitest-environment happy-dom
import { act, cleanup, fireEvent, screen, within } from '@testing-library/react'
import { useState } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { forever, renderScreen } from '../screenHarness'
import type { LegView, PredictionView } from '@/lib/kalshi/predictionViews'
import type { GameSummary } from '@/lib/model/timeline'
import { PredictionDetail } from '@/components/predictions/PredictionSheet'

const links = vi.hoisted(() => ({ getKalshiLinks: vi.fn() }))
vi.mock('@/lib/kalshi/cashOutServer', () => links)
vi.mock('@/lib/games/useLiveGame', () => ({
  useLiveGame: () => ({ data: undefined, isError: false }),
}))
vi.mock('@/components/charts/lazy', () => ({ OddsChart: () => null }))

beforeEach(() => {
  links.getKalshiLinks.mockImplementation(() => forever())
})
afterEach(cleanup)

const team = (id: string) => ({
  id,
  abbreviation: id.toUpperCase(),
  name: id,
  logoUrl: null,
  colors: { primary: '#1d428a', secondary: '#c8102e' },
})

const game = (away: string, home: string, status: 'final' | 'live') =>
  ({
    id: `g-${home}`,
    league: 'nba',
    status,
    startsAt: '2026-12-31T00:00:00Z',
    sportsDay: '2026-12-30',
    awayTeam: team(away),
    homeTeam: team(home),
    score: { away: 90, home: 101 },
    situation: null,
  }) as unknown as GameSummary

const leg = (
  title: string,
  status: LegView['status'],
  g: GameSummary,
  over: Partial<LegView> = {},
): LegView => ({
  title,
  side: 'yes',
  chance: status === 'pending' ? 0.6 : null,
  status,
  game: g,
  playerId: null,
  playerName: null,
  teamId: g.homeTeam.id,
  progress: null,
  ...over,
})

const harbor = leg('Harbor wins', 'won', game('oak', 'har', 'final'))
const milltown = leg('Milltown wins', 'pending', game('elm', 'mil', 'live'))
const pine = leg('Pinecrest wins', 'pending', game('ash', 'pin', 'live'))
const redfield = leg('Redfield wins', 'won', game('bay', 'red', 'final'))

const combo = (legs: Array<LegView>): PredictionView => ({
  id: 'p1',
  kind: 'combo',
  side: 'yes',
  title: 'Four to win',
  contracts: 60,
  cost: 7.5,
  status: 'open',
  result: null,
  payout: null,
  pnl: null,
  openedAt: '2026-12-30T20:00:00Z',
  settledAt: null,
  chance: 0.3,
  entryChance: 0.13,
  value: 11.4,
  history: [],
  legs,
})

/** Shows it, and hands back a refresh. */
async function show(first: PredictionView) {
  let refresh: (p: PredictionView) => void = () => {}
  function Screen() {
    const [p, setP] = useState(first)
    refresh = setP
    return (
      <PredictionDetail
        prediction={p}
        onNavigate={() => {}}
        frame={({ children }) => <div>{children}</div>}
      />
    )
  }
  renderScreen(Screen)
  await screen.findByText('Four to win')
  return (p: PredictionView) => act(() => refresh(p))
}

const bar = (name: string) =>
  screen.getByRole('button', { name: new RegExp(`^${name} (✓ )?Won$`) })
const isOpen = (name: string) => bar(name).getAttribute('aria-expanded')
/** The Games listed, by home team. */
const games = () => {
  const head = screen.queryByRole('heading', { name: /^\d+ games$|^The game$/ })
  if (!head) return []
  return within(head.closest('section')!)
    .getAllByRole('button')
    .map((b) => /HAR|MIL|PIN|RED/.exec(b.textContent)![0])
}

describe('A combo’s won Legs', () => {
  it('are only a bar each, and the rest are whole', async () => {
    await show(combo([harbor, milltown, pine, redfield]))
    expect([isOpen('Harbor wins'), isOpen('Redfield wins')]).toEqual([
      'false',
      'false',
    ])
    expect(screen.queryByLabelText('Hit')).toBeNull()
    expect(screen.getAllByLabelText('To play')).toHaveLength(2)
    expect(games()).toEqual(['MIL', 'PIN'])
    expect(screen.getByText('2 of 4 settled')).toBeTruthy()
  })

  it('open and fold each on its own, with their Game', async () => {
    await show(combo([harbor, milltown, pine, redfield]))
    const b = bar('Harbor wins')
    fireEvent.click(b)
    expect([isOpen('Harbor wins'), isOpen('Redfield wins')]).toEqual([
      'true',
      'false',
    ])
    const details = document.getElementById(b.getAttribute('aria-controls')!)!
    expect(within(details).getByRole('link').textContent).toContain('Final')
    expect(games()).toEqual(['HAR', 'MIL', 'PIN'])
    fireEvent.click(b)
    expect(isOpen('Harbor wins')).toBe('false')
    expect(games()).toEqual(['MIL', 'PIN'])
  })

  it('stay as they were left through a refresh in another order, and a new win folds', async () => {
    const refresh = await show(combo([harbor, milltown, pine, redfield]))
    fireEvent.click(bar('Redfield wins'))
    const won = { ...milltown, status: 'won' as const, chance: null }
    refresh(combo([{ ...redfield }, won, { ...harbor }, pine]))
    expect(
      ['Redfield wins', 'Milltown wins', 'Harbor wins'].map(isOpen),
    ).toEqual(['true', 'false', 'false'])
    expect(games()).toEqual(['RED', 'PIN'])
  })

  it('leave a Game another Leg is on, once', async () => {
    const over = { ...harbor, title: 'Over 224.5', teamId: null }
    const refresh = await show(
      combo([harbor, { ...over, status: 'pending', chance: 0.4 }]),
    )
    expect(games()).toEqual(['HAR'])
    fireEvent.click(bar('Harbor wins'))
    expect(games()).toEqual(['HAR'])
    fireEvent.click(bar('Harbor wins'))
    refresh(combo([harbor, { ...over, status: 'lost' }]))
    expect(games()).toEqual(['HAR'])
    refresh(combo([harbor, over]))
    expect(games()).toEqual([])
  })

  it('tell two that are just alike apart', async () => {
    await show(combo([harbor, { ...harbor }, milltown]))
    const both = () => screen.getAllByRole('button', { name: /^Harbor wins/ })
    fireEvent.click(both()[1])
    expect(both().map((b) => b.getAttribute('aria-expanded'))).toEqual([
      'false',
      'true',
    ])
  })

  it('leave a single, and a Leg settled in between, as they were', async () => {
    await show({ ...combo([harbor]), kind: 'single' })
    expect(screen.getByLabelText('Hit')).toBeTruthy()
    expect(screen.queryByRole('button', { name: /Won$/ })).toBeNull()
    cleanup()
    await show(combo([{ ...pine, settled: 'between' }, milltown]))
    expect(screen.getByLabelText('Settled in between')).toBeTruthy()
    expect(screen.queryByRole('button', { name: /Won$/ })).toBeNull()
  })
})
