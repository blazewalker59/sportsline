// @vitest-environment happy-dom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { renderScreen } from '../screenHarness'
import { gameSummary, play } from '../timeline/fixtures'
import { PlaySheet } from '@/components/games/PlayDetailScreen'

const games = vi.hoisted(() => ({ getPlayDetail: vi.fn() }))
const reactions = vi.hoisted(() => ({
  getReactions: vi.fn(),
  getMyReactions: vi.fn(),
  setReaction: vi.fn(),
}))
vi.mock('@/lib/games/server', () => games)
vi.mock('@/lib/reactions/server', () => reactions)
vi.mock('@/lib/reactions/share', () => ({
  captureNode: vi.fn(),
  copyImage: vi.fn(() => Promise.resolve(true)),
}))

const onClose = vi.fn()

beforeEach(() => {
  const game = gameSummary({ id: 'g1' }, '2026-11-29')
  const item = play(game, { id: 'play1', description: 'Grounds out' })
  games.getPlayDetail.mockResolvedValue({ item, game, players: [] })
  reactions.getReactions.mockResolvedValue({})
  reactions.setReaction.mockResolvedValue(undefined)
})
afterEach(() => {
  cleanup()
  vi.clearAllMocks()
})

const show = () =>
  renderScreen(() => <PlaySheet playId="play1" onClose={onClose} />)

describe('The Play page’s react button', () => {
  it('opens the emoji bar, saves the choice and shows it', async () => {
    show()
    const button = await screen.findByRole('button', { name: 'React' })
    fireEvent.click(button)
    expect(screen.getByRole('dialog', { name: 'React' })).toBeTruthy()
    reactions.getReactions.mockResolvedValue({
      play1: { counts: [{ emoji: '🔥', count: 1 }], mine: '🔥' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'React 🔥' }))
    expect(
      await screen.findByRole('button', { name: 'Your Reaction: 🔥' }),
    ).toBeTruthy()
    expect(reactions.setReaction).toHaveBeenCalledWith({
      data: { itemId: 'play1', emoji: '🔥' },
    })
    expect(screen.queryByRole('dialog', { name: 'React' })).toBeNull()
  })

  it('clears your Reaction when you choose it again', async () => {
    reactions.getReactions.mockResolvedValue({
      play1: { counts: [{ emoji: '🐐', count: 2 }], mine: '🐐' },
    })
    show()
    fireEvent.click(
      await screen.findByRole('button', { name: 'Your Reaction: 🐐' }),
    )
    const chosen = screen.getByRole('button', { name: 'React 🐐' })
    expect(document.activeElement).toBe(chosen)
    fireEvent.click(chosen)
    await waitFor(() =>
      expect(reactions.setReaction).toHaveBeenCalledWith({
        data: { itemId: 'play1', emoji: null },
      }),
    )
  })

  it('has the keyboard while open: Tab stays in it, Escape closes only it', async () => {
    show()
    const button = await screen.findByRole('button', { name: 'React' })
    fireEvent.click(button)
    const first = screen.getByRole('button', { name: 'React 🔥' })
    const last = screen.getByRole('button', { name: 'React 👏' })
    expect(document.activeElement).toBe(first)
    fireEvent.keyDown(first, { key: 'Tab', shiftKey: true })
    expect(document.activeElement).toBe(last)
    fireEvent.keyDown(last, { key: 'Tab' })
    expect(document.activeElement).toBe(first)
    fireEvent.keyDown(first, { key: 'Escape' })
    expect(screen.queryByRole('dialog', { name: 'React' })).toBeNull()
    expect(document.activeElement).toBe(button)
    await new Promise((r) => setTimeout(r, 300))
    expect(onClose).not.toHaveBeenCalled()
  })
})
