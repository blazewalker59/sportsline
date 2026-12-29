// @vitest-environment happy-dom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Poster } from '@/lib/kalshi/poster'

const state = vi.hoisted(() => ({
  drawn: [] as Array<string>,
  shared: [] as Array<[string, string]>,
}))

vi.mock('@/lib/share/image', () => ({
  drawPoster: (p: { background: string }) => {
    state.drawn.push(p.background)
    return Promise.resolve(new Blob([p.background]))
  },
  shareImage: async (image: Blob, name: string) => {
    state.shared.push([await image.text(), name])
  },
}))

const { ShareSheet } = await import('@/components/predictions/ShareWin')

const poster = (name: string): Poster => ({
  width: 1080,
  height: 1350,
  background: name,
  marks: [],
})
const posters = {
  post: poster('post'),
  story: poster('story'),
  hiddenPost: poster('hiddenPost'),
  hiddenStory: poster('hiddenStory'),
}
const send = () => {
  const keys = screen.getAllByRole<HTMLButtonElement>('button', {
    name: 'Share',
  })
  return keys[keys.length - 1]
}

describe('ShareSheet', () => {
  afterEach(cleanup)
  beforeEach(() => {
    localStorage.clear()
    state.drawn = []
    state.shared = []
    URL.createObjectURL = () => 'blob:x'
    URL.revokeObjectURL = () => {}
  })

  it('shares what’s previewed, amounts shown until they’re turned off', async () => {
    const { unmount } = render(
      <ShareSheet posters={posters} onClose={() => {}} />,
    )
    await waitFor(() => expect(send().disabled).toBe(false))
    fireEvent.click(send())
    await waitFor(() =>
      expect(state.shared).toEqual([['post', 'sportsline-post.png']]),
    )

    fireEvent.click(screen.getByRole('switch', { name: 'Show amounts' }))
    // The one with amounts can't be sent while the other is being drawn.
    expect(send().disabled).toBe(true)
    await waitFor(() => expect(send().disabled).toBe(false))
    fireEvent.click(send())
    await waitFor(() => expect(state.shared[1][0]).toBe('hiddenPost'))

    // The choice is kept.
    unmount()
    state.drawn = []
    render(<ShareSheet posters={posters} onClose={() => {}} />)
    await waitFor(() => expect(state.drawn).toContain('hiddenPost'))
    expect(state.drawn).not.toContain('post')
  })
})
