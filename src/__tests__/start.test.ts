/** Start's request check on server functions (src/start.ts). */

import { describe, expect, it } from 'vitest'
import { startInstance } from '@/start'

const ORIGIN = 'https://sportsline.dev'

/** What the request middleware does with a call: runs it, or refuses it. */
async function call(
  headers: Record<string, string>,
  handlerType: 'serverFn' | 'router' = 'serverFn',
): Promise<number | 'ran'> {
  const { requestMiddleware } = await startInstance.getOptions()
  expect(requestMiddleware).toHaveLength(1)
  const { server } = requestMiddleware![0].options as unknown as {
    server: (ctx: unknown) => Promise<Response | 'ran'>
  }
  const result = await server({
    request: new Request(`${ORIGIN}/_serverFn/abc`, {
      method: 'POST',
      headers,
    }),
    handlerType,
    next: () => Promise.resolve('ran'),
  })
  return result === 'ran' ? 'ran' : result.status
}

describe('the request check', () => {
  it.each([
    ['this page', { 'Sec-Fetch-Site': 'same-origin' }],
    ['an older browser’s Origin', { Origin: ORIGIN }],
    ['an older browser’s Referer', { Referer: `${ORIGIN}/fantasy` }],
  ])('runs a call from %s', async (_name, headers) => {
    expect(await call(headers)).toBe('ran')
  })

  it.each([
    ['another site', { 'Sec-Fetch-Site': 'cross-site' }],
    ['a sibling subdomain', { 'Sec-Fetch-Site': 'same-site' }],
    ['another Origin', { Origin: 'https://other.example' }],
    ['a lookalike Referer', { Referer: `${ORIGIN}.other.example/` }],
    ['nowhere it will say', {}],
  ])('refuses a call from %s', async (_name, headers) => {
    expect(await call(headers)).toBe(403)
  })

  it('leaves pages alone: a link from anywhere opens one', async () => {
    expect(await call({ 'Sec-Fetch-Site': 'cross-site' }, 'router')).toBe('ran')
  })
})
