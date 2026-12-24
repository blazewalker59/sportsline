/**
 * The Mac app and the iPhone app share one Rust client (native/src/api), and
 * installed builds keep calling what they shipped with. This reads every
 * `/api/v1` call out of that client and checks the server still answers it,
 * with that method: a route removed or renamed fails here, not in the app.
 *
 * What each route answers is covered beside it (v1*.test.ts) and held to
 * api/schema/, which the Rust types are written against.
 */

import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import type { CloudflareEnv } from '@/lib/db'
import { serveApiV1 } from '@/lib/api/v1'

// No session and no token: a route that exists answers 401 before anything
// is read, and one that doesn't is a 404 or 405.
vi.mock('@/lib/auth/server', () => ({
  getAuth: () => ({ api: { getSession: () => Promise.resolve(null) } }),
}))

const CLIENT = join(process.cwd(), 'native/src/api')

/** The client's source, less its test modules. */
const source = readdirSync(CLIENT)
  .filter((file) => file.endsWith('.rs') && !file.includes('test'))
  .map(
    (file) =>
      readFileSync(join(CLIENT, file), 'utf8').split('#[cfg(test)]')[0]!,
  )
  .join('\n')

/** `GET /api/v1/games/{id}` for each call, placeholders filled in. */
function nativeCalls(): Array<{ method: 'GET' | 'POST'; path: string }> {
  const calls = new Map<string, { method: 'GET' | 'POST'; path: string }>()
  const consts = new Map(
    [...source.matchAll(/const (\w+): &str = "(\/api\/v1\/[^"]+)"/g)].map(
      ([, name, path]) => [name!, path!],
    ),
  )
  const add = (method: 'GET' | 'POST', path: string) => {
    // A decision's `{verb}` is one of two routes; anything else is an id.
    const verbs = path.includes('{verb}') ? ['approve', 'reject'] : ['']
    for (const verb of verbs) {
      const filled = path.replace('{verb}', verb).replace(/\{\w+\}/g, 'x1')
      calls.set(`${method} ${filled}`, { method, path: filled })
    }
  }
  const call =
    /\b(get|post)\(\s*(?:\w+,\s*)?(?:&format!\(\s*)?(?:"(\/api\/v1\/[^"]+)"|([A-Z_]+))/g
  for (const [, verb, literal, name] of source.matchAll(call)) {
    const path = literal ?? consts.get(name!)
    if (path) add(verb === 'get' ? 'GET' : 'POST', path)
  }
  // `let path = format!("…"); self.get(&path, …)`
  const held =
    /let path = format!\("(\/api\/v1\/[^"]+)"\);\s*(?:match )?self\.get\b/g
  for (const [, path] of source.matchAll(held)) add('GET', path!)
  return [...calls.values()]
}

describe('the native apps’ calls', () => {
  const calls = nativeCalls()

  it('finds them all', () => {
    // Every path in the client is one of the calls found: a new way of
    // writing a call shows up here instead of going unchecked.
    const written = new Set(
      [...source.matchAll(/"(\/api\/v1\/[^"]+)"/g)].map(([, p]) => p!),
    )
    const found = calls.map((c) => c.path)
    for (const path of written) {
      const filled = path.replace('{verb}', 'approve').replace(/\{\w+\}/g, 'x1')
      expect(found, path).toContain(filled)
    }
    expect(written.size).toBeGreaterThan(30)
  })

  it.each(calls)('$method $path is served', async ({ method, path }) => {
    const res = await serveApiV1(
      new Request(`https://sportsline.dev${path}`, { method }),
      {} as CloudflareEnv,
    )
    expect(res.status).toBe(401)
  })

  it('would notice one that isn’t', async () => {
    const status = async (method: string, path: string) =>
      (
        await serveApiV1(
          new Request(`https://sportsline.dev/api/v1${path}`, { method }),
          {} as CloudflareEnv,
        )
      ).status
    expect(await status('GET', '/no-such-thing')).toBe(404)
    expect(await status('POST', '/viewer')).toBe(405)
  })

  // Builds up to 16 start from /me, until its Sunset (docs/adr/0013).
  it('still serves /me for older Mac builds', async () => {
    const res = await serveApiV1(
      new Request('https://sportsline.dev/api/v1/me'),
      {} as CloudflareEnv,
    )
    expect(res.status).toBe(401)
  })
})
