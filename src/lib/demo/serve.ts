/**
 * The reviewer's demo (docs/adr/0027): signing in to it, and every request
 * its tokens make. The same `/api/v1` answers them, over the demo's own env
 * (./env). Only the routes listed here are served: those that read and
 * write the database alone. Anything else, and any route added later, is
 * refused, so nothing in the demo can reach a real service. Server only.
 */

import { eq } from 'drizzle-orm'
import { z } from 'zod'
import { demoEnv, demoSignIn } from './env'
import { newDemoViewer, refreshDemo } from './store'
import { demoRace } from './world'
import type { standingsSchema } from '@/lib/api/entitySchemas'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { ViewerProfile } from '@/lib/viewer/session'
import { createToken, hashToken, newToken } from '@/lib/agents/tokens'
import { UNAUTHORIZED_HEADERS, authenticate } from '@/lib/api/auth'
import { connectLive } from '@/lib/api/live'
import { API_V1_PREFIX, apiError, serveApiV1 } from '@/lib/api/v1'
import { dbFromD1 } from '@/lib/db'
import { games, teams } from '@/lib/db/schema'
import { LEAGUES } from '@/lib/model/types'
import {
  allowed,
  deviceName,
  json,
  jsonText,
  refusal,
} from '@/lib/native/connect'
import { reportError } from '@/lib/ops/errors'

const signInInput = z.object({
  username: z.string().max(100),
  password: z.string().max(200),
  name: z.string().max(200).default('iPhone'),
})

/** `POST /native/connect/demo`: the reviewer's user name and password. */
export async function signInToDemo(
  request: Request,
  env: CloudflareEnv,
): Promise<Response> {
  const own = demoEnv(env)
  const expected = demoSignIn(env)
  if (!own || !expected)
    return refusal(404, 'not_found', 'The demo is switched off.')
  try {
    const text = await jsonText(request, 1_024)
    if (typeof text !== 'string') return text
    if (!(await allowed(request, env)))
      return refusal(
        429,
        'rate_limited',
        'Too many sign-ins from here. Try again in a minute.',
        { 'retry-after': '60' },
      )
    let body: unknown = null
    try {
      body = JSON.parse(text)
    } catch {
      // Not JSON: refused below.
    }
    const sent = signInInput.safeParse(body)
    if (
      !sent.success ||
      sent.data.username.trim().toLowerCase() !==
        expected.username.toLowerCase() ||
      // Hashes compared, so how long it takes says nothing of the password.
      (await hashToken(sent.data.password.trim())) !== expected.passwordHash
    )
      return refusal(
        400,
        'invalid_sign_in',
        'That user name or password isn’t right.',
      )
    const db = dbFromD1(own.DB)
    const viewerId = await newDemoViewer(db, Date.now())
    const { token } = await createToken(
      db,
      viewerId,
      deviceName(sent.data.name),
      ['read'],
      new Date(),
      'device',
      undefined,
      newToken().replace(/^sl_/, 'sl_demo_'),
    )
    return json(200, { token })
  } catch (error) {
    await reportError(env, 'demo', error, { step: 'sign-in' })
    return refusal(500, 'internal', 'Something went wrong. Try again.')
  }
}

/** Served as they are: they read or write the demo's database, no more. */
const SERVED: Record<string, ReadonlyArray<RegExp>> = {
  GET: [
    /^\/(me|viewer|outlook|games|reactions|predictions|fantasy|connections)$/,
    /^\/timeline(\/(scopes|stakes|changes))?$/,
    /^\/games\/[^/]+$/,
    /^\/predictions\/record(\/summary)?$/,
    /^\/predictions\/[^/]+$/,
    /^\/fantasy\/[^/]+$/,
    /^\/(last-night|who-has|sharp|sharp\/history)$/,
    /^\/(plays|teams)\/[^/]+$/,
    /^\/players\/[^/]+(\/(plays|detail))?$/,
    /^\/follows\/(search|teams)$/,
    /^\/alerts(\/phone)?$/,
    /^\/live-activity$/,
  ],
  POST: [
    /^\/(follows|reactions|read-marker|league-order|price-display)$/,
    /^\/(sign-out|account\/delete|alerts|last-night\/dismiss)$/,
    /^\/predictions\/change-display$/,
    /^\/fantasy\/leagues$/,
    /^\/fantasy\/big-nights\/[^/]+\/dismiss$/,
    /^\/who-has\/[^/]+\/answer$/,
    /^\/connections\/(kalshi|espn|sleeper)\/disconnect$/,
    /^\/(alerts|live-activity)\/phone\/remove$/,
  ],
}

type Made = (
  db: Database,
  viewer: ViewerProfile,
  params: Array<string>,
) => unknown

/** Answered here: the real ones ask someone else. */
const MADE: ReadonlyArray<[method: string, pattern: RegExp, answer: Made]> = [
  // Everything's read already.
  ['POST', /^\/(?:predictions|fantasy)\/sync$/, () => undefined],
  [
    'POST',
    /^\/sports-days\/(\d{4}-\d{2}-\d{2})\/ensure$/,
    async (db, _, [day]) => ({
      games: await db.$count(games, eq(games.sportsDay, day)),
      loading: false,
    }),
  ],
  [
    'GET',
    /^\/fantasy\/([^/]+)\/race$/,
    (_, viewer, [id]) =>
      id.startsWith(`${viewer.id}~`)
        ? demoRace(id.slice(viewer.id.length + 1), Date.now())
        : [],
  ],
  ['GET', /^\/standings\/(\w+)$/, (db, _, [league]) => standings(db, league)],
]

/** Every request a demo token makes, to `/api/v1` or `/live`. */
export async function serveDemo(
  request: Request,
  env: CloudflareEnv,
  url: URL,
): Promise<Response> {
  const own = demoEnv(env)
  const signedOut = (message: string) =>
    apiError(401, 'unauthorized', message, UNAUTHORIZED_HEADERS)
  // Switched off: every demo sign-in ends.
  if (!own) return signedOut('Unknown or revoked API token')
  const db = dbFromD1(own.DB)
  try {
    if (!url.pathname.startsWith(`${API_V1_PREFIX}/`))
      return await connectLive(request, own)
    const { method } = request
    const path = url.pathname.slice(API_V1_PREFIX.length)
    const auth = await authenticate(request, own)
    if (!auth.ok) return signedOut(auth.message)
    await refreshDemo(db, Date.now())

    for (const [verb, pattern, answer] of MADE) {
      const m = pattern.exec(path)
      if (verb !== method || !m) continue
      const body = await answer(
        db,
        auth.viewer,
        m.slice(1).map((part) => decodeURIComponent(part)),
      )
      return body === undefined
        ? new Response(null, { status: 204 })
        : json(200, body)
    }
    if (!SERVED[method]?.some((p) => p.test(path)))
      return apiError(
        403,
        'demo',
        'This is the demo account, so that’s switched off here.',
      )
    const response = await serveApiV1(request, own)
    if (path !== '/viewer' || !response.ok) return response
    return json(200, { ...(await response.json<object>()), demo: true })
  } catch (error) {
    await reportError(env, 'demo', error)
    return apiError(500, 'internal', 'Something went wrong. Try again.')
  }
}

/** The demo's teams in a League, in a table. */
async function standings(
  db: Database,
  league: string,
): Promise<z.output<typeof standingsSchema>> {
  const known = LEAGUES.find((l) => l === league) ?? 'nba'
  const rows = await db
    .select()
    .from(teams)
    .where(eq(teams.league, known))
    .orderBy(teams.id)
  return {
    league: known,
    season: null,
    teams: rows.map((t, i) => ({
      key: t.id,
      teamId: t.id,
      name: t.name,
      shortName: t.name.split(' ').at(-1) ?? t.name,
      abbreviation: t.abbreviation,
      logoUrl: null,
      colors: null,
      record: `${24 - i * 3}–${9 + i * 3}`,
      conferenceRecord: null,
      points: known === 'nhl' ? 50 - i * 6 : null,
      streak: i % 2 ? 'L1' : 'W2',
      clinched: null,
      conference: null,
      division: null,
      overallRank: i + 1,
      apRank: null,
    })),
    views: rows.length
      ? [
          {
            id: 'overall',
            label: 'League',
            tables: [
              {
                name: 'Demo teams',
                rows: rows.map((t, i) => ({
                  key: t.id,
                  rank: i + 1,
                  gamesBack: i === 0 ? '–' : String(i * 3),
                })),
                cuts: [],
              },
            ],
          },
        ]
      : [],
  }
}
