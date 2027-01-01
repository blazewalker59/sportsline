// @vitest-environment happy-dom
import { cleanup, fireEvent, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { forever, renderScreen } from '../screenHarness'
import type { EspnConnection } from '@/lib/fantasy/server'
import { FantasyScreen } from '@/components/fantasy/FantasyScreen'

// Server functions are Start RPC stubs a test can't serve, so the module
// is replaced: each fn answers like the server would.
const server = vi.hoisted(() => ({
  getEspnConnection: vi.fn(),
  getSleeperConnection: vi.fn(),
  getFantasy: vi.fn(),
  connectEspn: vi.fn(),
}))
vi.mock('@/lib/fantasy/server', () => server)
vi.mock('@/lib/ops/useClientErrors', () => ({ sendClientError: vi.fn() }))
vi.mock('@/components/layout/AppHeader', () => ({
  AppHeader: () => <header>Sportsline</header>,
}))

const ESPN: EspnConnection = {
  status: 'ok',
  lastError: null,
  syncedAt: '2026-11-17T12:00:00Z',
  movesEnabled: false,
  profile: 'read',
}

beforeEach(() => {
  server.getEspnConnection.mockResolvedValue(ESPN)
  server.getSleeperConnection.mockResolvedValue(null)
  server.getFantasy.mockResolvedValue([])
})
afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

describe('FantasyScreen', () => {
  it('holds the page’s shape while the connections are checked', async () => {
    server.getEspnConnection.mockReturnValue(forever())
    renderScreen(FantasyScreen)
    expect(
      await screen.findByRole('status', { name: 'Loading your connections' }),
    ).toBeTruthy()
  })

  it('a failed connection check says so, not “Connect”, and Try again checks again', async () => {
    server.getEspnConnection
      .mockRejectedValueOnce(new Error('offline'))
      .mockResolvedValueOnce(null)
    renderScreen(FantasyScreen)
    expect(await screen.findByText('Couldn’t load this')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Connect' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(
      (await screen.findAllByRole('button', { name: 'Connect' })).length,
    ).toBe(2)
    expect(server.getEspnConnection).toHaveBeenCalledTimes(2)
  })

  it('says why ESPN has no leagues, beside Sleeper’s', async () => {
    const say = async (profile: EspnConnection['profile'], words: RegExp) => {
      server.getEspnConnection.mockResolvedValue({ ...ESPN, profile })
      renderScreen(FantasyScreen)
      expect(await screen.findByText(words)).toBeTruthy()
      cleanup()
    }
    await say('none', /no Fantasy profile for the sign-in you connected/)
    await say('unread', /didn’t answer when we looked/)
    await say('read', /lists no leagues this season/)
    server.getFantasy.mockResolvedValue([
      {
        id: 's',
        sport: 'football',
        provider: 'sleeper',
        name: 'Dynasty',
        teamName: null,
        enabled: true,
        lastError: null,
        matchup: null,
      },
    ])
    await say('none', /no Fantasy profile for the sign-in you connected/)
  })

  it('shows skeletons while the leagues load', async () => {
    server.getFantasy.mockReturnValue(forever())
    renderScreen(FantasyScreen)
    expect(
      (await screen.findAllByRole('status', { name: 'Loading your leagues' }))
        .length,
    ).toBe(2)
  })

  it('failed leagues fail in place under the connections, and Try again reads them again', async () => {
    server.getFantasy
      .mockRejectedValueOnce(new Error('offline'))
      .mockResolvedValueOnce([])
    renderScreen(FantasyScreen)
    const alert = await screen.findByRole('alert')
    expect(within(alert).getByText('Couldn’t load your leagues.')).toBeTruthy()
    expect(screen.getByText('Connections')).toBeTruthy()
    fireEvent.click(within(alert).getByRole('button', { name: 'Try again' }))
    expect(
      await screen.findByText(/ESPN lists no leagues this season/),
    ).toBeTruthy()
    expect(server.getFantasy).toHaveBeenCalledTimes(2)
  })

  describe('back from the ESPN bookmark', () => {
    beforeEach(() => {
      server.getEspnConnection.mockResolvedValue(null)
      server.connectEspn.mockResolvedValue({ leagues: 1 })
      window.location.hash = '#espn_s2=a%252Bb&swid=%7BSWID%7D'
    })
    afterEach(() => {
      history.replaceState(null, '', window.location.pathname)
    })

    it('asks before connecting, and wipes the address either way', async () => {
      renderScreen(FantasyScreen)
      const heading = await screen.findByText('Connect this ESPN account?')
      expect(window.location.hash).toBe('')
      expect(server.connectEspn).not.toHaveBeenCalled()
      fireEvent.click(
        within(heading.parentElement!).getByRole('button', { name: 'Connect' }),
      )
      await vi.waitFor(() =>
        expect(server.connectEspn).toHaveBeenCalledTimes(1),
      )
      expect(server.connectEspn.mock.calls[0]?.[0]).toMatchObject({
        data: { swid: '{SWID}', espnS2: 'a+b' },
      })
    })

    it('“Don’t connect” forgets it and connects nothing', async () => {
      renderScreen(FantasyScreen)
      fireEvent.click(
        await screen.findByRole('button', { name: 'Don’t connect' }),
      )
      expect(await screen.findByText('The easy way')).toBeTruthy()
      expect(screen.queryByText('Connect this ESPN account?')).toBeNull()
      expect(server.connectEspn).not.toHaveBeenCalled()
    })
  })
})
