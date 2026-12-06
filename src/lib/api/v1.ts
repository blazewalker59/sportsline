/**
 * `/api/v1`: the public, versioned JSON API (docs/adr/0013, docs/api-v1.md).
 * A thin transport over the same handlers the web app's server functions
 * run: each route parses its input with the handler's own zod schema,
 * calls the handler as the authenticated Viewer, and answers JSON. Errors
 * always come back as `{ error: { code, message } }`.
 *
 * Read-only for now: the slice a native client needs to show the live
 * Timeline and a Game.
 */

import { ZodError } from 'zod'
import { UNAUTHORIZED_HEADERS, authenticate } from './auth'
import type { ApiError, ApiErrorCode } from './schemas'
import type { CloudflareEnv } from '@/lib/db'
import type { ViewerContext } from '@/lib/viewer/context'
import { MCP_REQUESTS_PER_MINUTE, rateLimit } from '@/lib/agents/rateLimit'
import { dbFromD1 } from '@/lib/db'
import { gameDetailInput, readGameDetail } from '@/lib/games/read'
import { reportError } from '@/lib/ops/errors'
import {
  gamesInput,
  readGames,
  readTimeline,
  timelineInput,
} from '@/lib/timeline/read'
import { UserError } from '@/lib/userError'
import { readViewerState } from '@/lib/viewer/read'

export const API_V1_PREFIX = '/api/v1'

/** One route: its handler, given the Viewer and the request's URL. */
type Route = (ctx: ViewerContext, url: URL, params: Array<string>) => unknown

const ROUTES: Array<[RegExp, Route]> = [
  [/^\/me$/, (ctx) => readViewerState(ctx)],
  [
    /^\/timeline$/,
    (ctx, url) =>
      readTimeline(
        ctx,
        timelineInput.parse({
          sportsDay: param(url, 'sportsDay'),
          follows: param(url, 'follows'),
          includeRoutine: flag(param(url, 'includeRoutine')),
          before: param(url, 'before'),
        }),
      ),
  ],
  [
    /^\/games$/,
    (ctx, url) =>
      readGames(ctx, gamesInput.parse({ sportsDay: param(url, 'sportsDay') })),
  ],
  [
    /^\/games\/([^/]+)$/,
    async (ctx, _url, [gameId]) => {
      const detail = await readGameDetail(
        ctx,
        gameDetailInput.parse({ gameId: decoded(gameId) }),
      )
      if (!detail) throw new UserError('No such Game', 404)
      return detail
    },
  ],
]

export function apiError(
  status: number,
  code: ApiErrorCode,
  message: string,
  headers?: Record<string, string>,
): Response {
  const body: ApiError = { error: { code, message } }
  return Response.json(body, {
    status,
    headers: { 'cache-control': 'no-store', ...headers },
  })
}

export async function serveApiV1(
  request: Request,
  env: CloudflareEnv,
): Promise<Response> {
  const url = new URL(request.url)
  const path = url.pathname.slice(API_V1_PREFIX.length) || '/'
  const match = ROUTES.map(
    ([pattern, route]) => [pattern.exec(path), route] as const,
  ).find(([m]) => m)
  if (!match) return apiError(404, 'not_found', 'No such endpoint')
  if (request.method !== 'GET') {
    return apiError(405, 'method_not_allowed', 'Only GET is served', {
      allow: 'GET',
    })
  }

  const auth = await authenticate(request, env)
  if (!auth.ok)
    return apiError(401, 'unauthorized', auth.message, UNAUTHORIZED_HEADERS)

  // A token shares its allowance with /mcp (docs/adr/0007); the web app's
  // session isn't limited, as its server functions aren't. A counter that
  // can't be reached lets the request through.
  if (auth.via === 'token') {
    const wait = await rateLimit(env, auth.caller).catch(
      async (error: unknown) => {
        await reportError(env, 'api', error, { step: 'rate-limit' })
        return 0
      },
    )
    if (wait > 0) {
      return apiError(
        429,
        'rate_limited',
        `Too many requests: at most ${MCP_REQUESTS_PER_MINUTE} a minute per token. Try again in ${wait} seconds.`,
        { 'retry-after': String(wait) },
      )
    }
  }

  const [m, route] = match
  const ctx: ViewerContext = { db: dbFromD1(env.DB), env, viewer: auth.viewer }
  try {
    const body = await route(ctx, url, m!.slice(1))
    return Response.json(body, { headers: { 'cache-control': 'no-store' } })
  } catch (error) {
    if (error instanceof ZodError) {
      const issue = error.issues[0]
      const where = issue?.path.length ? `${issue.path.join('.')}: ` : ''
      return apiError(
        400,
        'bad_request',
        `${where}${issue?.message ?? 'Invalid request'}`,
      )
    }
    if (error instanceof UserError) {
      return apiError(
        error.status,
        error.status === 401
          ? 'unauthorized'
          : error.status === 404
            ? 'not_found'
            : 'bad_request',
        error.message,
      )
    }
    await reportError(env, 'api', error, {
      path: url.pathname,
      viewerId: auth.viewer.id,
    })
    return apiError(500, 'internal', 'Something went wrong. Try again.')
  }
}

function param(url: URL, name: string): string | undefined {
  return url.searchParams.get(name) ?? undefined
}

/** A path segment as sent; a malformed escape is the client's mistake. */
function decoded(segment: string): string {
  try {
    return decodeURIComponent(segment)
  } catch {
    throw new UserError('Malformed path')
  }
}

/** `true`/`1` and `false`/`0`; anything else is left for zod to refuse. */
function flag(value: string | undefined): boolean | string | undefined {
  if (value === 'true' || value === '1') return true
  if (value === 'false' || value === '0') return false
  return value
}
