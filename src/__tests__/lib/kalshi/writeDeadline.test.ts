import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type * as Keys from '@/lib/kalshi/keys'
import type { KalshiAccount } from '@/lib/kalshi/client'
import { KalshiError, WRITE_TIMEOUT_MS, signedPost } from '@/lib/kalshi/client'

vi.mock('@/lib/kalshi/keys', async (original) => ({
  ...(await original<typeof Keys>()),
  signMessage: () => Promise.resolve('signed'),
}))

const account = { keyId: 'k', signer: {} } as unknown as KalshiAccount

describe('a write to Kalshi', () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })
  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  it('is given up on when Kalshi never answers: once, and not as a refusal', async () => {
    const fetch = vi.fn(
      (_url: string, init: RequestInit) =>
        new Promise<Response>((_, reject) => {
          init.signal!.addEventListener('abort', () =>
            reject(init.signal!.reason as Error),
          )
        }),
    )
    vi.stubGlobal('fetch', fetch)
    const sent = signedPost(account, '/portfolio/orders', {}).catch(
      (error: unknown) => error,
    )
    await vi.advanceTimersByTimeAsync(WRITE_TIMEOUT_MS + 1_000)
    const error = await sent
    // Only a KalshiError counts as "nothing happened"; this may have.
    expect(error).not.toBeInstanceOf(KalshiError)
    expect(error).toMatchObject({ name: 'TimeoutError' })
    expect(fetch).toHaveBeenCalledTimes(1)
  })

  it('still reads an answer and a refusal', async () => {
    vi.useRealTimers()
    vi.stubGlobal('fetch', () => Promise.resolve(Response.json({ id: 'o' })))
    expect(await signedPost(account, '/portfolio/orders', {})).toEqual({
      id: 'o',
    })
    vi.stubGlobal('fetch', () =>
      Promise.resolve(new Response('insufficient_balance', { status: 400 })),
    )
    await expect(
      signedPost(account, '/portfolio/orders', {}),
    ).rejects.toMatchObject({ status: 400 })
  })
})
