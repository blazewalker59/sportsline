import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type * as Client from '@/lib/fantasy/client'

const HOUR = 60 * 60_000

describe('quickSchedule', () => {
  let client: typeof Client
  const wire = { settings: { proTeams: [] } }
  const fetched = vi.fn<typeof fetch>()

  beforeEach(async () => {
    vi.resetModules()
    fetched.mockReset()
    vi.stubGlobal('fetch', fetched)
    client = await import('@/lib/fantasy/client')
  })
  afterEach(() => {
    vi.unstubAllGlobals()
    vi.useRealTimers()
  })
  const down = () =>
    fetched.mockImplementation(() =>
      Promise.resolve(new Response('', { status: 503 })),
    )

  it('tries once, then leaves it a minute', async () => {
    down()
    expect(await client.quickSchedule('football', 2026, 0)).toBeNull()
    expect(await client.quickSchedule('football', 2026, 59_000)).toBeNull()
    expect(fetched).toHaveBeenCalledTimes(1)
    fetched.mockImplementation(() => Promise.resolve(Response.json(wire)))
    expect(await client.quickSchedule('football', 2026, 60_000)).toEqual(wire)
  })

  it('falls back to the last one read, however old', async () => {
    fetched.mockImplementation(() => Promise.resolve(Response.json(wire)))
    await client.quickSchedule('football', 2026, 0)
    down()
    expect(await client.quickSchedule('football', 2026, 9 * HOUR)).toEqual(wire)
    expect(await client.quickSchedule('basketball', 2027, 0)).toBeNull()
  })

  it('gives up on one that hangs after a second', async () => {
    vi.useFakeTimers()
    fetched.mockImplementation(
      (_url, init) =>
        new Promise((_, reject) => {
          init?.signal?.addEventListener('abort', () =>
            reject(init.signal!.reason as Error),
          )
        }),
    )
    const read = client.quickSchedule('football', 2026, 0)
    await vi.advanceTimersByTimeAsync(1_000)
    expect(await read).toBeNull()
  })
})
