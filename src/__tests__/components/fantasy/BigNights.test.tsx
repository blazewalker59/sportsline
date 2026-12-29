// @vitest-environment happy-dom
/** The Big night card, and the Roster move sheet it opens. */

import {
  act,
  cleanup,
  fireEvent,
  screen,
  waitFor,
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { renderScreen } from '../screenHarness'
import type { BigNightView } from '@/lib/fantasy/bigNightRead'
import type { MoveOptions } from '@/lib/fantasy/rosterMoves'
import { BigNights } from '@/components/fantasy/BigNights'

const server = vi.hoisted(() => ({
  getEspnConnection: vi.fn(),
  getSleeperConnection: vi.fn(),
  getFantasy: vi.fn(),
  getBigNights: vi.fn(),
  getMoveOptions: vi.fn(),
  dismissBigNight: vi.fn(),
  makeMove: vi.fn(),
}))
vi.mock('@/lib/fantasy/server', () => server)
vi.mock('@/lib/ops/useClientErrors', () => ({ sendClientError: vi.fn() }))

const team = (id: string) => ({
  id,
  abbreviation: id,
  name: id,
  logoUrl: null,
  colors: null,
})
const night = (over: Partial<BigNightView['player']> = {}) =>
  ({
    id: 'L7:gm:1',
    leagueId: 'L7',
    leagueName: 'Hardwood Heroes',
    sport: 'basketball',
    player: {
      espnId: 1,
      name: 'Collin Gillespie',
      positionId: 1,
      proTeamId: 21,
      injury: null,
      owned: 12,
      ownedChange: null,
      waivers: false,
      projected: null,
      ...over,
    },
    game: {
      id: 'gm',
      league: 'nba',
      sportsDay: '2026-12-28',
      status: 'live',
      startsAt: '2026-12-29T01:00:00Z',
      awayTeam: team('PHX'),
      homeTeam: team('CHI'),
      score: { away: 82, home: 77 },
      situation: { segmentLabel: 'Q3 1:12', detail: {} },
    },
    figures: [
      { label: 'Points', value: '27', normal: '12.4 avg' },
      { label: '3PM', value: '6', normal: '2.1 avg' },
      { label: 'Fantasy', value: '48.5', normal: '24.6 avg' },
    ],
  }) as unknown as BigNightView

const OPTIONS: MoveOptions = {
  enabled: true,
  roster: [],
  budget: null,
  landsOn: { period: 71, date: '2026-12-29', isNow: false },
  moves: [],
}

beforeEach(() => {
  server.getEspnConnection.mockResolvedValue({
    status: 'ok',
    lastError: null,
    syncedAt: null,
    movesEnabled: true,
  })
  server.getSleeperConnection.mockResolvedValue(null)
  server.getFantasy.mockResolvedValue([])
  server.getBigNights.mockResolvedValue([night()])
  server.getMoveOptions.mockResolvedValue(OPTIONS)
  server.dismissBigNight.mockResolvedValue({ id: 'L7:gm:1' })
})
afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

describe('BigNights', () => {
  it('shows what they’ve done over their normal, and their live Game', async () => {
    renderScreen(BigNights)
    expect(await screen.findByText('Collin Gillespie')).toBeTruthy()
    for (const said of ['27', '12.4 avg', '48.5', '24.6 avg', 'Q3 1:12'])
      expect(screen.getByText(said)).toBeTruthy()
  })

  it('+ opens the move sheet, and nothing is sent until Confirm', async () => {
    renderScreen(BigNights)
    fireEvent.click(
      await screen.findByRole('button', { name: 'Add Collin Gillespie' }),
    )
    const confirm = await screen.findByRole('button', { name: 'Confirm add' })
    expect(screen.getByText(/Takes effect Tuesday, December 29/)).toBeTruthy()
    expect(server.makeMove).not.toHaveBeenCalled()
    server.makeMove.mockResolvedValue({
      id: 'm',
      kind: 'add',
      add: { espnId: 1, name: 'Collin Gillespie' },
      drop: null,
      bid: null,
      landsOn: null,
      status: 'done',
      reason: null,
      createdAt: '',
      updatedAt: '',
    })
    fireEvent.click(confirm)
    await waitFor(() => expect(server.makeMove).toHaveBeenCalledTimes(1))
    expect(server.makeMove.mock.calls[0][0].data).toMatchObject({
      leagueId: 'L7',
      kind: 'add',
      add: { espnId: 1 },
    })
  })

  it('claims a waiver Player', async () => {
    server.getBigNights.mockResolvedValue([night({ waivers: true })])
    renderScreen(BigNights)
    expect(await screen.findByText('Waivers')).toBeTruthy()
    fireEvent.click(
      screen.getByRole('button', { name: 'Claim Collin Gillespie' }),
    )
    expect(
      await screen.findByRole('button', { name: 'Confirm claim' }),
    ).toBeTruthy()
  })

  it('says so, and can’t confirm, once somebody else has them', async () => {
    const { queryClient } = renderScreen(BigNights)
    fireEvent.click(
      await screen.findByRole('button', { name: 'Add Collin Gillespie' }),
    )
    await screen.findByRole('button', { name: 'Confirm add' })
    server.getBigNights.mockResolvedValue([])
    await act(() => queryClient.invalidateQueries({ queryKey: ['big-nights'] }))
    expect(
      await screen.findByText('Collin Gillespie isn’t available any more.'),
    ).toBeTruthy()
    expect(
      screen
        .getByRole('button', { name: 'Confirm add' })
        .hasAttribute('disabled'),
    ).toBe(true)
  })

  it('says so when the league can’t be read, rather than nothing', async () => {
    server.getMoveOptions.mockRejectedValue(new Error('down'))
    renderScreen(BigNights)
    fireEvent.click(
      await screen.findByRole('button', { name: 'Add Collin Gillespie' }),
    )
    expect(
      await screen.findByRole('button', { name: 'Try again' }),
    ).toBeTruthy()
  })

  it('hides a Player at once', async () => {
    renderScreen(BigNights)
    const hide = await screen.findByRole('button', {
      name: 'Hide Collin Gillespie for a week',
    })
    server.getBigNights.mockResolvedValue([])
    fireEvent.click(hide)
    await waitFor(() =>
      expect(screen.queryByText('Collin Gillespie')).toBeNull(),
    )
    expect(server.dismissBigNight).toHaveBeenCalledWith({
      data: { id: 'L7:gm:1' },
    })
  })

  it('shows nothing when nobody is, or the read fails', async () => {
    server.getBigNights.mockRejectedValue(new Error('down'))
    renderScreen(BigNights)
    await waitFor(() => expect(server.getBigNights).toHaveBeenCalled())
    expect(screen.queryByText('Big night, available')).toBeNull()
  })
})
