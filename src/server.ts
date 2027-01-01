/// <reference types="@cloudflare/workers-types" />
/**
 * Custom Cloudflare Worker entry (same shape as dreamteam).
 *
 * Serves Better Auth (`/api/auth/*`), the health check, logo copies
 * (`/logo`), the LiveHub WebSocket (`/live`), the MCP server for Agents
 * (`/mcp`) and the public JSON API for native clients (`/api/v1/*`,
 * docs/adr/0013) and its browser sign-in (`/native/connect`) directly; everything else falls through to TanStack
 * Start inside a per-request context carrying the env. Also exports the
 * Durable Object classes, and keeps the Scheduler loop running
 * (docs/adr/0001, "Scheduling"), from requests and from a five-minute Cron
 * Trigger as a safety net. Every response but a WebSocket upgrade gets the
 * security headers (src/lib/securityHeaders.ts).
 */

import {
  createStartHandler,
  defaultStreamHandler,
} from '@tanstack/react-start/server'
import type { CloudflareEnv } from '@/lib/db'
import { isDemoToken } from '@/lib/demo/env'
import { connectLive } from '@/lib/api/live'
import { getAuth } from '@/lib/auth/server'
import { canonicalRedirect } from '@/lib/canonical'
import { serverRequestContext } from '@/lib/db'
import { LIVE_PATH } from '@/lib/live/LiveHub'
import { LOGO_PATH, serveLogo } from '@/lib/logoProxy'
import {
  APPLE_APP_SITE_PATH,
  serveAppleAppSite,
} from '@/lib/native/appleAppSite'
import { isLegalPath, serveLegal } from '@/lib/legal/pages'
import { adminEmails, reportError } from '@/lib/ops/errors'
import {
  CSP_REPORT_PATH,
  receiveCspReport,
  withSecurityHeaders,
} from '@/lib/securityHeaders'
import { registerSealing } from '@/lib/sealed/keys'

export { LiveCard } from '@/lib/liveCard/LiveCard'
export { LiveGame } from '@/lib/live/LiveGame'
export { LiveHub } from '@/lib/live/LiveHub'
export { Scheduler } from '@/lib/live/Scheduler'
export { ViewerSync } from '@/lib/live/ViewerSync'

/** Where Agents reach the MCP server; the same path as `endpoint.MCP_PATH`. */
const MCP_PATH = '/mcp'
/** The public JSON API; the same prefix as `v1.API_V1_PREFIX`. */
const API_V1_PREFIX = '/api/v1'
/** The native app's sign-in; the same path as `connect.CONNECT_PATH`. */
const NATIVE_CONNECT_PATH = '/native/connect'

/**
 * Any request makes sure the Scheduler loop is running, at most once per
 * isolate per few minutes (a per-isolate throttle; correctness never depends
 * on it, since `ensureRunning` is idempotent).
 */
const KICK_EVERY_MS = 5 * 60_000
let lastKick = 0

function ensureScheduler(env: CloudflareEnv): Promise<void> {
  lastKick = Date.now()
  return env.SCHEDULER.get(env.SCHEDULER.idFromName('global')).ensureRunning()
}

const startFetch = createStartHandler(defaultStreamHandler) as (
  request: Request,
  env: CloudflareEnv,
  ctx: ExecutionContext,
) => Promise<Response>

/** The response to one request, before the security headers. */
async function route(
  request: Request,
  env: CloudflareEnv,
  ctx: ExecutionContext,
  url: URL,
): Promise<Response> {
  registerSealing(env)
  // One canonical address (one sign-in, one cache): www and workers.dev
  // permanently redirect to the same path on CANONICAL_HOST.
  const redirect = canonicalRedirect(url, request.method, env.CANONICAL_HOST)
  if (redirect) return redirect

  // The deploy smoke check hits /health, which starts the loop right away.
  if (url.pathname === '/health') {
    try {
      await env.DB.prepare('SELECT 1').first()
      await ensureScheduler(env)
      return Response.json({
        ok: true,
        version: __SPORTSLINE_VERSION__ || undefined,
        // Someone can reach the admin screen: false is a lost secret.
        owner: adminEmails(env).length > 0,
      })
    } catch {
      return Response.json({ ok: false }, { status: 503 })
    }
  }

  if (url.pathname === LOGO_PATH && request.method === 'GET') {
    return serveLogo(url, request)
  }

  if (url.pathname === APPLE_APP_SITE_PATH) return serveAppleAppSite(env)

  // Privacy, terms and support: for anyone, signed in or not.
  if (isLegalPath(url.pathname)) return serveLegal(request, url)

  if (url.pathname === CSP_REPORT_PATH) return receiveCspReport(request)

  if (Date.now() - lastKick > KICK_EVERY_MS) {
    ctx.waitUntil(
      ensureScheduler(env).catch((error: unknown) =>
        reportError(env, 'scheduler', error),
      ),
    )
  }

  // The reviewer's demo (docs/adr/0027): its tokens go nowhere else, so
  // nothing below ever sees one.
  if (
    isDemoToken(request.headers.get('authorization')) &&
    (url.pathname === LIVE_PATH || url.pathname.startsWith(`${API_V1_PREFIX}/`))
  ) {
    const { serveDemo } = await import('@/lib/demo/serve')
    return serveDemo(request, env, url)
  }

  if (url.pathname === LIVE_PATH) {
    // For signed-in Viewers, like everything else: the web app's session
    // cookie, or a native client's API token (docs/adr/0013).
    return connectLive(request, env)
  }

  // The public JSON API (docs/adr/0013): the same handlers as the web
  // app's server functions, for native clients. Loaded on first use, as
  // /mcp is.
  if (
    url.pathname === API_V1_PREFIX ||
    url.pathname.startsWith(`${API_V1_PREFIX}/`)
  ) {
    const { serveApiV1 } = await import('@/lib/api/v1')
    return serveApiV1(request, env)
  }

  // Agents sign in with an API token, not a session (docs/adr/0007). The
  // MCP server loads on its first call: a page view never needs it, so it
  // stays out of what every new isolate evaluates before its first request.
  if (url.pathname === MCP_PATH) {
    const { serveMcp } = await import('@/lib/agents/endpoint')
    return serveMcp(request, env)
  }

  // The native apps' "Sign in with browser" (docs/adr/0013): straight into
  // the Google sign-in, then back to the app: a Mac's loopback listener, or
  // an iPhone's redirect with a code it redeems at /token.
  if (url.pathname === `${NATIVE_CONNECT_PATH}/demo`) {
    const { signInToDemo } = await import('@/lib/demo/serve')
    return signInToDemo(request, env)
  }
  if (url.pathname === `${NATIVE_CONNECT_PATH}/apple`) {
    const { signInWithApple } = await import('@/lib/native/appleSignIn')
    return signInWithApple(request, env)
  }
  if (
    url.pathname === NATIVE_CONNECT_PATH ||
    ['complete', 'token', 'done', 'options'].some(
      (step) => url.pathname === `${NATIVE_CONNECT_PATH}/${step}`,
    )
  ) {
    const { serveNativeConnect } = await import('@/lib/native/connect')
    return serveNativeConnect(request, env)
  }

  // Kalshi's sign-in (docs/adr/0022): who we are, and the way back to the
  // app. The app finishes it over /api/v1, with its own token.
  if (url.pathname.startsWith('/native/kalshi/') && request.method === 'GET') {
    const { CLIENT_PATH, RETURN_PATH, serveKalshiReturn } =
      await import('@/lib/kalshi/oauth')
    if (url.pathname === CLIENT_PATH || url.pathname === RETURN_PATH)
      return serveKalshiReturn(url, env)
  }

  if (url.pathname.startsWith('/api/auth')) {
    return getAuth(env, url.origin).handler(request)
  }

  return serverRequestContext.run({ headers: request.headers, env }, async () =>
    startFetch(await hideAdmin(request, url), env, ctx),
  )
}

/**
 * The admin screen, asked for by anyone but the owner, is answered as an
 * address that doesn't exist, to the byte (docs/adr/0018). The route
 * refuses them itself, whatever gets past this, but its refusal would name
 * what it refused.
 */
async function hideAdmin(request: Request, url: URL): Promise<Request> {
  if (url.pathname.toLowerCase() !== '/admin') return request
  const { ownerAsking } = await import('@/lib/ops/owner')
  if (await ownerAsking()) return request
  const nowhere = new URL(url)
  nowhere.pathname = '/none'
  return new Request(nowhere, request)
}

export default {
  async fetch(
    request: Request,
    env: CloudflareEnv,
    ctx: ExecutionContext,
  ): Promise<Response> {
    const url = new URL(request.url)
    return withSecurityHeaders(await route(request, env, ctx, url), url)
  },

  /**
   * A safety net, not the schedule: every five minutes, make sure the
   * Scheduler loop is running (docs/adr/0001, "Scheduling"). Harmless if
   * the trigger never fires, and a no-op while the loop runs.
   */
  async scheduled(
    _controller: ScheduledController,
    env: CloudflareEnv,
  ): Promise<void> {
    await ensureScheduler(env).catch((error: unknown) =>
      reportError(env, 'scheduler', error),
    )
  },
}
