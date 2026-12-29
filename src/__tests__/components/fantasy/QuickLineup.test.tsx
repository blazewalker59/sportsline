// @vitest-environment happy-dom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { renderScreen } from '../screenHarness'
import { caseLineup } from '../../helpers/lineupCases'
import type { FantasyLeagueView } from '@/lib/fantasy/server'
import { GuardCards, QuickLineupSheet } from '@/components/fantasy/QuickLineup'
import { LineupConflict } from '@/lib/userError'

const server = vi.hoisted(() => ({
  getLineup: vi.fn(),
  setLineup: vi.fn(),
  getLineupChange: vi.fn(),
}))
vi.mock('@/lib/fantasy/server', () => server)

const at = Date.now() + 41 * 60_000 - 5_000
const games = [{ startsAt: at, tbd: false }]
const lineupOf = (injury: string | null = 'OUT', to = [1]) =>
  caseLineup({
    owned: [],
    rows: [
      {
        id: 1,
        name: 'Devin Booker',
        slot: 1,
        injury,
        games,
        average: 40,
        to: [12],
      },
      { id: 2, name: 'Tyrese Maxey', slot: 12, games, average: 43.3, to },
    ],
  }).lineup
const league = {
  id: 'l1',
  sport: 'basketball',
  provider: 'espn',
  name: 'Hardwood Heroes',
  matchup: { scoringType: 'H2H_POINTS', mine: { lineup: [] } },
  guard: {
    period: 1,
    locksAt: new Date(at).toISOString(),
    out: [
      {
        espnId: 1,
        name: 'Devin Booker',
        slot: 'SG',
        injury: 'OUT',
        locksAt: new Date(at).toISOString(),
        in: { espnId: 2, name: 'Tyrese Maxey' },
      },
    ],
  },
} as unknown as FantasyLeagueView

const show = () =>
  renderScreen(() => <QuickLineupSheet league={league} onClose={() => {}} />)
const set = () => screen.findByRole('button', { name: 'Set lineup' })

beforeEach(() => server.getLineup.mockResolvedValue(lineupOf()))
afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

describe('Quick lineup', () => {
  it('shows the moves and sends nothing until it’s told, then once', async () => {
    server.setLineup.mockResolvedValue({ status: 'done', reason: null })
    show()
    const key = await set()
    expect(screen.getByText('BN → SG')).toBeTruthy()
    expect(screen.getByText('SG → BN')).toBeTruthy()
    expect(screen.getByText('41 min')).toBeTruthy()
    expect(server.setLineup).not.toHaveBeenCalled()
    fireEvent.click(key)
    fireEvent.click(key)
    expect(await screen.findByText('Set')).toBeTruthy()
    expect(server.setLineup).toHaveBeenCalledTimes(1)
    expect(server.setLineup.mock.calls[0][0].data).toMatchObject({
      leagueId: 'l1',
      period: 1,
      revision: 'r1',
      landsOn: 1,
      moves: [
        { espnId: 2, toSlotId: 1 },
        { espnId: 1, toSlotId: 12 },
      ],
    })
  })

  it('reads again when ESPN’s isn’t the one shown', async () => {
    server.setLineup.mockRejectedValueOnce(
      new LineupConflict('Tyrese Maxey is locked.', 'player_locked'),
    )
    show()
    const key = await set()
    const before = server.getLineup.mock.calls.length
    fireEvent.click(key)
    expect(await screen.findByText('Tyrese Maxey is locked.')).toBeTruthy()
    await waitFor(() =>
      expect(server.getLineup.mock.calls.length).toBeGreaterThan(before),
    )
  })

  it('sends the same change again after no answer', async () => {
    server.setLineup
      .mockRejectedValueOnce(new Error('network'))
      .mockResolvedValueOnce({
        status: 'refused',
        reason: 'That slot is full.',
      })
    show()
    fireEvent.click(await set())
    await screen.findByText('No answer. Try again.')
    fireEvent.click(await set())
    expect(await screen.findByText('That slot is full.')).toBeTruthy()
    const [a, b] = server.setLineup.mock.calls.map((c) => c[0].data)
    expect(b).toEqual(a)
  })

  it('says when it’s already set, or no one can start', async () => {
    server.getLineup.mockResolvedValue(lineupOf(null, []))
    const first = show()
    expect(await screen.findByText('Already set')).toBeTruthy()
    cleanup()
    void first
    server.getLineup.mockResolvedValue(lineupOf('OUT', []))
    show()
    expect(
      await screen.findByText('No one on your bench can start'),
    ).toBeTruthy()
    expect(screen.getByText('Not SG')).toBeTruthy()
    expect(screen.getByRole('link', { name: 'Find an SG' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Set lineup' })).toBeNull()
  })

  it('offers no Set lineup with roster moves off', async () => {
    server.getLineup.mockResolvedValue({
      ...lineupOf(),
      editable: false,
      readOnlyReason: 'moves_off',
    })
    show()
    expect(await screen.findByText('Turn on roster moves')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Set lineup' })).toBeNull()
  })
})

describe('Lineup guard’s card', () => {
  it('opens Quick lineup, or the Matchup where it can’t be set', async () => {
    const onQuick = vi.fn()
    const onMatchup = vi.fn()
    const sleeper = { ...league, id: 'l2', provider: 'sleeper' } as const
    renderScreen(() => (
      <GuardCards
        leagues={[league, sleeper, { ...league, id: 'l3', guard: undefined }]}
        onQuick={onQuick}
        onMatchup={onMatchup}
      />
    ))
    fireEvent.click(await screen.findByRole('button', { name: 'Quick lineup' }))
    fireEvent.click(screen.getByRole('button', { name: 'Matchup' }))
    expect(onQuick).toHaveBeenCalledWith('l1')
    expect(onMatchup).toHaveBeenCalledWith('l2')
    expect(screen.getAllByText(/Locks in 41 min/)).toHaveLength(2)
  })
})
