// @vitest-environment happy-dom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { signInWithGoogle } from '@/lib/auth/client'
import { Landing, MAC_APP_URL } from '@/components/landing/Landing'
import { PLAYS } from '@/components/landing/plays'

// The sign-in client makes no request until it's called; here it's a spy.
vi.mock('@/lib/auth/client', () => ({ signInWithGoogle: vi.fn() }))

/** The visitor's motion setting, as matchMedia reports it. */
function prefersReducedMotion(reduce: boolean) {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query: string) =>
      ({
        matches: query.includes('reduced-motion') ? reduce : false,
        media: query,
        addEventListener: () => {},
        removeEventListener: () => {},
      }) as unknown as MediaQueryList,
  )
}

beforeEach(() => {
  // Load the engine at once instead of waiting for an idle main thread.
  vi.stubGlobal('requestIdleCallback', (cb: () => void) => {
    cb()
    return 0
  })
})

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.mocked(signInWithGoogle).mockClear()
})

const stage = () =>
  screen.getByRole('group', { name: 'Key plays, illustrative' })

describe('Landing', () => {
  it('says what Sportsline is, closing on live', () => {
    prefersReducedMotion(true)
    render(<Landing />)
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe(
      'Every play that matters, live.',
    )
  })

  it('signs in with Google from every sign-in key', () => {
    prefersReducedMotion(true)
    render(<Landing />)
    const keys = [
      screen.getByRole('button', { name: 'Sign in' }),
      ...screen.getAllByRole('button', { name: 'Continue with Google' }),
    ]
    expect(keys).toHaveLength(3)
    for (const key of keys) fireEvent.click(key)
    expect(signInWithGoogle).toHaveBeenCalledTimes(3)
  })

  it('says kindly why someone who isn’t on the list can’t come in', () => {
    render(<Landing signInError="not_invited" />)
    const said = screen.getByRole('alert').textContent
    expect(said).toContain('You’re not on the list yet')
    expect(said).toContain('just for friends')
  })

  it('says a sign-in didn’t finish, but not to someone who closed it', () => {
    const { unmount } = render(<Landing signInError="state_mismatch" />)
    expect(screen.getByRole('alert').textContent).toContain('Try it again')
    unmount()
    render(<Landing signInError="access_denied" />)
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('offers the Mac app', () => {
    prefersReducedMotion(true)
    render(<Landing />)
    const links = screen.getAllByRole('link', { name: /mac app/i })
    expect(links.length).toBeGreaterThan(0)
    for (const link of links)
      expect(link.getAttribute('href')).toBe(MAC_APP_URL)
  })

  it('heads its sections for a screen reader', () => {
    prefersReducedMotion(true)
    render(<Landing />)
    for (const name of [
      'Three ways to watch',
      'Sportsline for Mac',
      'Set up in a minute',
    ]) {
      expect(screen.getByRole('region', { name })).toBeTruthy()
    }
  })

  it('puts every play on the stage as text, in a toggle that turns it over', () => {
    prefersReducedMotion(true)
    render(<Landing />)
    const plays = within(stage()).getAllByRole('button', { pressed: false })
    expect(plays.length).toBeGreaterThanOrEqual(3)
    const walkOff = PLAYS.find((p) => p.id === 'lad-walkoff')!
    const card = plays.find((b) => b.textContent.includes(walkOff.text))!
    // Front and back both read: the play, the score, and what it swung.
    expect(card.textContent).toContain('Walk-off')
    expect(card.textContent).toContain('Win chance')
    expect(card.textContent).toContain(walkOff.stake!.text)
    fireEvent.click(card)
    expect(card.getAttribute('aria-pressed')).toBe('true')
  })

  it('stays a still stage with reduced motion: the engine never loads', async () => {
    prefersReducedMotion(true)
    render(<Landing />)
    // Give a pending load every chance to land.
    await new Promise((r) => setTimeout(r, 50))
    expect(stage().hasAttribute('data-live')).toBe(false)
    expect(screen.queryByRole('button', { name: 'Drop a big play' })).toBeNull()
  })

  it('hands over to the live engine after first paint', async () => {
    prefersReducedMotion(false)
    render(<Landing />)
    expect(
      await screen.findByRole('button', { name: 'Drop a big play' }),
    ).toBeTruthy()
    expect(stage().hasAttribute('data-live')).toBe(true)
    // The pause key: the demo can be stopped.
    const pause = screen.getByRole('button', { name: 'Pause the demo' })
    fireEvent.click(pause)
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: 'Play the demo' }),
      ).toBeTruthy(),
    )
  })
})
