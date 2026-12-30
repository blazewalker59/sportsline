// @vitest-environment happy-dom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { renderScreen } from '../screenHarness'
import { AccountScreen } from '@/components/account/AccountScreen'
import { SignInRequired } from '@/lib/userError'

const calls = vi.hoisted(() => ({ remove: vi.fn(), forget: vi.fn() }))
vi.mock('@/lib/viewer/server', () => ({ deleteMyAccount: calls.remove }))
vi.mock('@/lib/viewer/leave', () => ({
  forgetHere: calls.forget,
  signOutHere: vi.fn(),
}))

const button = (name: string) => screen.findByRole('button', { name })
const replace = vi.fn()

describe('Your account', () => {
  beforeEach(() => {
    vi.spyOn(window.location, 'replace').mockImplementation(replace)
    calls.forget.mockResolvedValue(undefined)
  })
  afterEach(() => {
    cleanup()
    vi.restoreAllMocks()
    vi.clearAllMocks()
  })

  it('asks first, and says what stays as it is', async () => {
    renderScreen(AccountScreen)
    fireEvent.click(await button('Delete my account'))
    expect(document.body.textContent).toContain(
      'Nothing changes at Kalshi, ESPN or Sleeper.',
    )
    fireEvent.click(await button('Keep it'))
    expect(calls.remove).not.toHaveBeenCalled()
  })

  it.each([
    ['deletes it, and forgets it here', () => Promise.resolve()],
    [
      'knows a second try’s “sign in” means the first worked',
      () => Promise.reject(new SignInRequired()),
    ],
  ])('%s', async (_, answer) => {
    calls.remove.mockImplementation(answer)
    renderScreen(AccountScreen)
    fireEvent.click(await button('Delete my account'))
    fireEvent.click(await button('Delete my account'))
    await waitFor(() =>
      expect(replace).toHaveBeenCalledWith('/?error=account_deleted'),
    )
    expect(calls.forget).toHaveBeenCalled()
  })

  it('doesn’t say it’s gone when it can’t tell', async () => {
    calls.remove.mockRejectedValue(new Error('down'))
    renderScreen(AccountScreen)
    fireEvent.click(await button('Delete my account'))
    fireEvent.click(await button('Delete my account'))
    expect((await screen.findByRole('alert')).textContent).toContain(
      'couldn’t tell',
    )
    expect(calls.forget).not.toHaveBeenCalled()
  })
})
