import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { WireMove } from '@/lib/fantasy/moves'
import { postMove } from '@/lib/fantasy/client'

/** postMove against a stubbed fetch; nothing is ever sent to ESPN. */
describe('postMove', () => {
  beforeEach(() => void vi.useFakeTimers())
  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  const send = () =>
    postMove(
      { espnS2: 's2', swid: '{00000000-0000-0000-0000-000000000000}' },
      'football',
      2026,
      '1',
      {} as WireMove,
    )

  it("returns ESPN's answer once, leaving no timer", async () => {
    const fetchMock = vi.fn(() =>
      Promise.resolve(new Response('{"id":"t1"}', { status: 200 })),
    )
    vi.stubGlobal('fetch', fetchMock)
    expect(await send()).toEqual({ status: 200, body: { id: 't1' } })
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(vi.getTimerCount()).toBe(0)
  })

  it('is unknown, and never resent, when ESPN does not answer', async () => {
    const fetchMock = vi.fn(
      (_url: string, init?: RequestInit) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener('abort', () =>
            reject(init.signal?.reason),
          )
        }),
    )
    vi.stubGlobal('fetch', fetchMock)
    const sent = send()
    await vi.advanceTimersByTimeAsync(20_000)
    expect(await sent).toEqual({ status: null, body: null })
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(vi.getTimerCount()).toBe(0)
  })
})
