/// <reference types="@cloudflare/workers-types" />
/**
 * The Worker the LiveGame model test runs on tear's Cloudflare host
 * (live-game.tear.ts). It re-exports the production LiveGame and LiveHub
 * and adds only what a test needs:
 *
 * - `cloudflare:workers` (workerd's module, which Bun lacks) as a Bun
 *   runtime module giving the DurableObject base class;
 * - Source calls (https://statsapi.mlb.com) sent to the test's fake
 *   `source` service instead;
 * - a `fetch` that applies the D1 migrations and seeds the Game's Teams
 *   (`/setup`), and forwards `/track` and `/refresh` to the Game's LiveGame
 *   over RPC, as the schedule sync and Game pages do.
 *
 * The production server entry (src/server.ts) imports Vite virtual
 * modules and doesn't load outside Vite, hence this thin one.
 */

import type { TrackRequest } from '@/lib/live/LiveGame'

interface BunRuntime {
  plugin: (plugin: {
    name: string
    setup: (build: {
      module: (
        specifier: string,
        load: () => { loader: 'object'; exports: Record<string, unknown> },
      ) => void
    }) => void
  }) => void
}

const shim = globalThis as unknown as {
  Bun: BunRuntime
  sportslineCloudflareShim?: boolean
}
if (!shim.sportslineCloudflareShim) {
  shim.sportslineCloudflareShim = true
  shim.Bun.plugin({
    name: 'cloudflare:workers',
    setup(build) {
      build.module('cloudflare:workers', () => ({
        loader: 'object',
        exports: {
          DurableObject: class DurableObject {
            constructor(
              protected ctx: unknown,
              protected env: unknown,
            ) {}
          },
        },
      }))
    },
  })
}

const { LiveGame: ProductionLiveGame } = await import('@/lib/live/LiveGame')
const { LiveHub: ProductionLiveHub } = await import('@/lib/live/LiveHub')

export const GAME_ID = 'gm_1'
const SOURCE_HOST = 'https://statsapi.mlb.com'

interface TestEnv {
  DB: D1Database
  LIVE_GAME: DurableObjectNamespace
  SOURCE_URL: string
  MIGRATIONS: string
}

/** The fake Source's base URL, once an object has been given its env. */
let sourceUrl = ''
const platformFetch = globalThis.fetch
globalThis.fetch = ((input: RequestInfo | URL, init?: RequestInit) => {
  const url = typeof input === 'string' ? input : input.toString()
  return platformFetch(
    url.startsWith(SOURCE_HOST) && sourceUrl
      ? sourceUrl.replace(/\/$/, '') + url.slice(SOURCE_HOST.length)
      : input,
    init,
  )
}) as typeof fetch

export class LiveGame extends ProductionLiveGame {
  constructor(ctx: DurableObjectState, env: TestEnv) {
    super(ctx, env as never)
    sourceUrl = env.SOURCE_URL
  }
}

export class LiveHub extends ProductionLiveHub {}

export const TRACKED: TrackRequest = {
  gameId: GAME_ID,
  league: 'mlb',
  sourceGameId: '4242',
  sportsDay: '2026-10-08',
  awayTeam: {
    id: 'tm_away',
    abbreviation: 'NYY',
    logoUrl: null,
    name: 'New York Yankees',
  },
  homeTeam: {
    id: 'tm_home',
    abbreviation: 'BOS',
    logoUrl: null,
    name: 'Boston Red Sox',
  },
}

const SEED = [
  "INSERT INTO teams (id,league,name,abbreviation) VALUES ('tm_away','mlb','New York Yankees','NYY'),('tm_home','mlb','Boston Red Sox','BOS')",
  `INSERT INTO games (id,league,sports_day,starts_at,status,away_team_id,home_team_id,away_score,home_score,updated_at) VALUES ('${GAME_ID}','mlb','2026-10-08','2026-10-08T17:00:00Z','scheduled','tm_away','tm_home',0,0,'2026-10-08T00:00:00Z')`,
]

async function setup(env: TestEnv): Promise<void> {
  const statements = env.MIGRATIONS.split('--> statement-breakpoint')
    .map((s) => s.trim())
    .filter(Boolean)
  for (const sql of [...statements, ...SEED]) await env.DB.prepare(sql).run()
}

interface LiveGameRpc {
  track: (game: TrackRequest, delayMs?: number) => Promise<void>
  refresh: () => Promise<boolean>
}

export default {
  async fetch(request: Request, env: TestEnv): Promise<Response> {
    const path = new URL(request.url).pathname
    if (path === '/setup') {
      await setup(env)
      return Response.json({ ok: true })
    }
    const game = env.LIVE_GAME.get(
      env.LIVE_GAME.idFromName(GAME_ID),
    ) as unknown as LiveGameRpc
    if (path === '/track') {
      await game.track(TRACKED)
      return Response.json({ ok: true })
    }
    if (path === '/refresh') {
      // A Game page's refresh fails with its poll (a Source error or
      // timeout); the page shows what's stored.
      try {
        return Response.json({ polled: await game.refresh() })
      } catch (error) {
        return Response.json({ error: String(error) }, { status: 502 })
      }
    }
    return new Response('not found', { status: 404 })
  },
}
