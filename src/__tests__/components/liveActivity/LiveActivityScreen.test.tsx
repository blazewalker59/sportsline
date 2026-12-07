// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { renderScreen, viewerState } from '../screenHarness'
import type { LiveActivityView } from '@/lib/liveActivity/schema'
import {
  LiveActivityScreen,
  MODE_HINTS,
} from '@/components/liveActivity/LiveActivityScreen'
import { STYLES, StylePicker } from '@/components/liveActivity/StylePicker'

const server = vi.hoisted(() => ({
  getLiveActivity: vi.fn(),
  setLiveActivity: vi.fn(),
  sendLiveActivityTest: vi.fn(),
}))
vi.mock('@/lib/liveActivity/server', () => server)
vi.mock('@/lib/ops/useClientErrors', () => ({ sendClientError: vi.fn() }))
vi.mock('@/components/layout/AppHeader', () => ({
  AppHeader: () => <header>Sportsline</header>,
}))

function view(
  over: Partial<LiveActivityView['status']> = {},
): LiveActivityView {
  return {
    settings: {
      mode: 'auto',
      pinnedGameId: null,
      pinnedLeagueRowId: null,
      style: 'standard',
    },
    configured: true,
    status: {
      message: 'Nothing live to show',
      showing: null,
      focus: null,
      lastError: null,
      lastSentAt: '2026-12-07T04:10:00.000Z',
      ...over,
    },
    games: [],
    matchups: [],
  }
}

const owner = viewerState({ isAdmin: true })

beforeEach(() => {
  server.getLiveActivity.mockResolvedValue(view())
})
afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

describe('StylePicker', () => {
  it('offers every layout as a radio, the current one checked', () => {
    render(<StylePicker value="ring" onChange={() => {}} />)
    const radios = screen.getAllByRole('radio')
    expect(radios.map((r) => r.textContent)).toEqual(STYLES.map(([, n]) => n))
    expect(
      screen.getByRole('radio', { name: 'Ring' }).getAttribute('aria-checked'),
    ).toBe('true')
    expect(
      radios.filter((r) => r.getAttribute('aria-checked') === 'true'),
    ).toHaveLength(1)
  })

  it('answers a tap with the layout', () => {
    const onChange = vi.fn()
    render(<StylePicker value="standard" onChange={onChange} />)
    fireEvent.click(screen.getByRole('radio', { name: 'Terminal' }))
    expect(onChange).toHaveBeenCalledWith('terminal')
  })

  it('wraps to three across before five, never one cramped row', () => {
    render(<StylePicker value="hero" onChange={() => {}} />)
    const group = screen.getByRole('radiogroup', {
      name: 'Live Activity layout',
    })
    expect(group.className).toContain('grid-cols-6')
    expect(group.className).toContain('@min-[22rem]:grid-cols-5')
    expect(group.className).not.toContain('grid-flow-col')
  })
})

describe('LiveActivityScreen', () => {
  it('says the mode in one short line', async () => {
    renderScreen(LiveActivityScreen, { viewer: owner })
    expect(await screen.findByText(MODE_HINTS.auto)).toBeTruthy()
    for (const hint of Object.values(MODE_HINTS))
      expect(hint.length).toBeLessThanOrEqual(70)
    expect(screen.getByRole('heading', { name: 'Show' })).toBeTruthy()
  })

  it('shows nothing live without a stale update time', async () => {
    renderScreen(LiveActivityScreen, { viewer: owner })
    expect(await screen.findByText('Nothing live')).toBeTruthy()
    expect(screen.queryByText(/Updated/)).toBeNull()
    // The engine's routine status isn't repeated beneath it.
    expect(screen.queryByText('Nothing live to show')).toBeNull()
  })

  it('shows the card on the phone and when it last changed', async () => {
    server.getLiveActivity.mockResolvedValue(
      view({ showing: 'KC @ DEN', message: 'Showing KC @ DEN' }),
    )
    renderScreen(LiveActivityScreen, { viewer: owner })
    expect(await screen.findByText('KC @ DEN')).toBeTruthy()
    expect(screen.getByText(/^Updated /)).toBeTruthy()
  })

  it('keeps a status that says more than the headline', async () => {
    server.getLiveActivity.mockResolvedValue(
      view({ message: 'Hark unreachable; retrying' }),
    )
    renderScreen(LiveActivityScreen, { viewer: owner })
    expect(await screen.findByText('Hark unreachable; retrying')).toBeTruthy()
  })

  it('saves a layout picked from the tiles', async () => {
    server.setLiveActivity.mockResolvedValue(view())
    renderScreen(LiveActivityScreen, { viewer: owner })
    fireEvent.click(await screen.findByRole('radio', { name: 'Steps' }))
    await vi.waitFor(() =>
      expect(server.setLiveActivity).toHaveBeenCalledWith({
        data: expect.objectContaining({ mode: 'auto', style: 'steps' }),
      }),
    )
  })
})
