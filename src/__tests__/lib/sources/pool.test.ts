import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  BROWSER_USER_AGENT,
  FETCH_TIMEOUT_MS,
  LIVE_POLL,
  fetchWithRetry,
  getJson,
  mapPool,
  withDeadline,
} from '@/lib/sources/pool'

describe('mapPool', () => {
  it('keeps order and never exceeds the limit', async () => {
    let inFlight = 0
    let peak = 0
    const out = await mapPool([1, 2, 3, 4, 5, 6, 7], 3, async (n) => {
      inFlight++
      peak = Math.max(peak, inFlight)
      await new Promise((r) => setTimeout(r, 5 * (8 - n)))
      inFlight--
      return n * 10
    })
    expect(out).toEqual([10, 20, 30, 40, 50, 60, 70])
    expect(peak).toBe(3)
  })
})

describe('fetchWithRetry', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('retries a 429, honoring Retry-After, then returns the success', async () => {
    const responses = [
      new Response('', { status: 429, headers: { 'retry-after': '2' } }),
      new Response('ok', { status: 200 }),
    ]
    vi.stubGlobal(
      'fetch',
      vi.fn(() => Promise.resolve(responses.shift()!)),
    )
    const waits: Array<number> = []
    const res = await fetchWithRetry('https://x', undefined, (ms) => {
      waits.push(ms)
      return Promise.resolve()
    })
    expect(res.status).toBe(200)
    expect(waits).toEqual([2000])
  })

  it('gives up after a few attempts and does not retry a 404', async () => {
    const fetchMock = vi.fn(() =>
      Promise.resolve(new Response('', { status: 429 })),
    )
    vi.stubGlobal('fetch', fetchMock)
    const res = await fetchWithRetry('https://x', undefined, () =>
      Promise.resolve(),
    )
    expect(res.status).toBe(429)
    expect(fetchMock).toHaveBeenCalledTimes(4)

    const notFound = vi.fn(() =>
      Promise.resolve(new Response('', { status: 404 })),
    )
    vi.stubGlobal('fetch', notFound)
    expect((await fetchWithRetry('https://x')).status).toBe(404)
    expect(notFound).toHaveBeenCalledTimes(1)
  })
})

describe('getJson', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('retries a 429, then parses the JSON', async () => {
    const responses = [
      new Response('', { status: 429, headers: { 'retry-after': '0.001' } }),
      new Response(JSON.stringify({ ok: true }), { status: 200 }),
    ]
    const fetchMock = vi.fn(() => Promise.resolve(responses.shift()!))
    vi.stubGlobal('fetch', fetchMock)
    const read = getJson('NHL')
    await expect(read<{ ok: boolean }>('https://x')).resolves.toEqual({
      ok: true,
    })
    expect(fetchMock).toHaveBeenCalledTimes(2)
  })

  it('sends a browser User-Agent, which ESPN requires', async () => {
    const fetchMock = vi.fn((_url: string, _init?: RequestInit) =>
      Promise.resolve(new Response('{}', { status: 200 })),
    )
    vi.stubGlobal('fetch', fetchMock)
    await getJson('ESPN')('https://site.api.espn.com/x')
    const headers = new Headers(fetchMock.mock.calls[0][1]?.headers)
    expect(headers.get('user-agent')).toBe(BROWSER_USER_AGENT)
    expect(headers.get('user-agent')).toMatch(/^Mozilla\/5\.0 /)
  })

  it('names the source when the response is not ok', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(() => Promise.resolve(new Response('', { status: 404 }))),
    )
    const read = getJson('MLB StatsAPI')
    await expect(read('https://statsapi.mlb.com/api/x')).rejects.toThrow(
      'MLB StatsAPI 404 for https://statsapi.mlb.com/api/x',
    )
  })
})

describe('timeouts and live polls', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('abandons a call that does not answer in time, naming the source', async () => {
    // A Source that never answers, until the request is aborted.
    const fetchMock = vi.fn(
      (_url: string, init?: RequestInit) =>
        new Promise<Response>((_resolve, reject) => {
          init?.signal?.addEventListener('abort', () =>
            reject(init.signal?.reason),
          )
        }),
    )
    vi.stubGlobal('fetch', fetchMock)
    await expect(
      getJson('NHL', { timeoutMs: 10 })('https://api-web.nhle.com/x'),
    ).rejects.toThrow('NHL timed out after 10ms for https://api-web.nhle.com/x')
    // Retrying is about 429s and 5xxs; a timeout fails the call.
    expect(fetchMock).toHaveBeenCalledTimes(1)
  })

  it('gives every call a deadline by default', async () => {
    const fetchMock = vi.fn((_url: string, _init?: RequestInit) =>
      Promise.resolve(new Response('{}', { status: 200 })),
    )
    vi.stubGlobal('fetch', fetchMock)
    await getJson('ESPN')('https://x')
    expect(fetchMock.mock.calls[0][1]?.signal).toBeInstanceOf(AbortSignal)
  })

  it('makes a live poll a single attempt, leaving backoff to its pacing', async () => {
    const fetchMock = vi.fn(() =>
      Promise.resolve(new Response('', { status: 429 })),
    )
    vi.stubGlobal('fetch', fetchMock)
    await expect(getJson('NHL', LIVE_POLL)('https://x')).rejects.toThrow(
      'NHL 429 for https://x',
    )
    expect(fetchMock).toHaveBeenCalledTimes(1)
  })
})

/**
 * A timer left running keeps a Durable Object active, and billed, until it
 * fires (docs/adr/0001, "Duration"), so none may outlive its call.
 */
describe('timers end with the call', () => {
  beforeEach(() => void vi.useFakeTimers())
  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  /** A body that sends `first`, then waits for `finish` or the abort. */
  function slowBody(first: string, signal?: AbortSignal | null) {
    let finish = (_rest: string) => {}
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        const bytes = (text: string) => new TextEncoder().encode(text)
        controller.enqueue(bytes(first))
        finish = (rest) => {
          controller.enqueue(bytes(rest))
          controller.close()
        }
        signal?.addEventListener('abort', () => controller.error(signal.reason))
      },
    })
    return { body, finish: (rest: string) => finish(rest) }
  }

  it('leaves none after a success, an error status or a failed call', async () => {
    const answers: Array<() => Promise<Response>> = [
      () => Promise.resolve(new Response('{"ok":true}')),
      () => Promise.resolve(new Response('', { status: 404 })),
      () => Promise.reject(new TypeError('network down')),
    ]
    vi.stubGlobal('fetch', () => answers.shift()!())
    const read = getJson('NHL')
    await expect(read('https://x')).resolves.toEqual({ ok: true })
    expect(vi.getTimerCount()).toBe(0)
    await expect(read('https://x')).rejects.toThrow('NHL 404')
    expect(vi.getTimerCount()).toBe(0)
    await expect(read('https://x')).rejects.toThrow('network down')
    expect(vi.getTimerCount()).toBe(0)
  })

  it('leaves none behind from an attempt it retries', async () => {
    const statuses = [503, 429, 200]
    vi.stubGlobal('fetch', () =>
      Promise.resolve(new Response('{}', { status: statuses.shift() })),
    )
    const pending: Array<number> = []
    await fetchWithRetry('https://x', undefined, () => {
      pending.push(vi.getTimerCount())
      return Promise.resolve()
    })
    expect(pending).toEqual([0, 0])
    expect(vi.getTimerCount()).toBe(0)
  })

  it('keeps the deadline until the body has arrived, then ends it', async () => {
    const { body, finish } = slowBody('{"a":')
    vi.stubGlobal('fetch', () => Promise.resolve(new Response(body)))
    const reading = getJson('NHL')('https://x')
    await vi.advanceTimersByTimeAsync(FETCH_TIMEOUT_MS - 1)
    expect(vi.getTimerCount()).toBe(1)
    finish('1}')
    await expect(reading).resolves.toEqual({ a: 1 })
    expect(vi.getTimerCount()).toBe(0)
  })

  it('abandons a body that stalls, naming the source', async () => {
    vi.stubGlobal('fetch', (_url: string, init?: RequestInit) =>
      Promise.resolve(new Response(slowBody('{"a":', init?.signal).body)),
    )
    const reading = expect(getJson('NHL')('https://x')).rejects.toThrow(
      `NHL timed out after ${FETCH_TIMEOUT_MS}ms for https://x`,
    )
    await vi.advanceTimersByTimeAsync(FETCH_TIMEOUT_MS)
    await reading
    expect(vi.getTimerCount()).toBe(0)
  })

  it('still reports an error status whose body stalls', async () => {
    vi.stubGlobal('fetch', (_url: string, init?: RequestInit) =>
      Promise.resolve(
        new Response(slowBody('oops', init?.signal).body, { status: 403 }),
      ),
    )
    const reading = fetchWithRetry('https://x')
    await vi.advanceTimersByTimeAsync(FETCH_TIMEOUT_MS)
    const res = await reading
    expect(res.status).toBe(403)
    expect(await res.text()).toBe('')
  })

  it("aborts on the caller's own signal too", async () => {
    vi.stubGlobal(
      'fetch',
      (_url: string, init?: RequestInit) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener('abort', () =>
            reject(init.signal?.reason),
          )
        }),
    )
    const caller = new AbortController()
    const reading = expect(
      fetchWithRetry('https://x', { signal: caller.signal }),
    ).rejects.toThrow('left the page')
    caller.abort(new Error('left the page'))
    await reading
    expect(vi.getTimerCount()).toBe(0)
  })

  it('passes the status, headers and body on', async () => {
    vi.stubGlobal('fetch', () =>
      Promise.resolve(
        new Response('a body', {
          status: 418,
          headers: { 'x-requests-remaining': '7' },
        }),
      ),
    )
    const res = await fetchWithRetry('https://x')
    expect(res.status).toBe(418)
    expect(res.headers.get('x-requests-remaining')).toBe('7')
    expect(await res.text()).toBe('a body')
  })

  it('withDeadline aborts late work with a TimeoutError', async () => {
    const late = expect(
      withDeadline(
        50,
        (signal) =>
          new Promise((_resolve, reject) => {
            signal.addEventListener('abort', () => reject(signal.reason))
          }),
      ),
    ).rejects.toMatchObject({ name: 'TimeoutError' })
    await vi.advanceTimersByTimeAsync(50)
    await late
  })
})
