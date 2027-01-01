/**
 * `/api/v1`: the public, versioned JSON API (docs/adr/0013, docs/api-v1.md).
 * A thin transport over the same handlers the web app's server functions
 * run: each route parses its input with the handler's own zod schema,
 * calls the handler as the authenticated Viewer, and answers JSON. Errors
 * always come back as `{ error: { code, message } }`.
 *
 * Reads: the live Timeline, a Game, the Viewer's Predictions and Fantasy
 * leagues. Actions ("Actions from native"): POSTs from a device token, each
 * gated by a scope (`account`; `trade` and `roster` only once the Viewer
 * switches them on for that Mac) and run once per `Idempotency-Key`.
 * An account that isn't connected reads as `linked: false`; connecting one
 * is ./connectionRoutes.
 */

import { ZodError } from 'zod'
import { and, eq } from 'drizzle-orm'
import { UNAUTHORIZED_HEADERS, authenticate } from './auth'
import {
  IDEMPOTENCY_KEY,
  claimKey,
  keepAnswer,
  releaseKey,
  sha256,
} from './idempotency'
import { CONNECTION_ROUTES } from './connectionRoutes'
import { EXTRA_ROUTES } from './v1Extras'
import { ENTITY_ROUTES } from './entityRoutes'
import type { Authenticated } from './auth'
import type { Device, TokenScope } from '@/lib/agents/tokens'
import type {
  ApiError,
  ApiErrorCode,
  fantasySchema,
  predictionRecordSchema,
  predictionsSchema,
} from './schemas'
import type { z } from 'zod'
import type { CloudflareEnv } from '@/lib/db'
import type { ViewerContext } from '@/lib/viewer/context'
import { appBuild, tellCard } from '@/lib/liveCard/phones'
import {
  DEVICE_ACTIONS_PER_MINUTE,
  DEVICE_REQUESTS_PER_MINUTE,
  MCP_REQUESTS_PER_MINUTE,
  rateLimit,
} from '@/lib/agents/rateLimit'
import { dbFromD1 } from '@/lib/db'
import { gameDetailInput, readGameDetail } from '@/lib/games/read'
import { gameLinesInput, readGameLines } from '@/lib/games/linesRead'
import { reportError } from '@/lib/ops/errors'
import {
  gamesInput,
  readGames,
  readTimeline,
  timelineInput,
} from '@/lib/timeline/read'
import { readScopeTabs } from '@/lib/timeline/scopes'
import {
  readTimelineStakes,
  timelineStakesInput,
} from '@/lib/timeline/stakesRead'
import { outlookInput, readOutlook } from '@/lib/outlook/read'
import {
  readTimelineChanges,
  timelineChangesInput,
} from '@/lib/timeline/changes'
import {
  LandingChanged,
  LineupConflict,
  PriceConflict,
  TooSoon,
  TryAgain,
  UserError,
} from '@/lib/userError'
import { deleteAccount, deleteAccountInput } from '@/lib/viewer/deleteAccount'
import { hangUp } from '@/lib/live/liveSockets'
import { readViewerState, viewerView } from '@/lib/viewer/read'
import { apiScopes, revokeDevice } from '@/lib/agents/tokens'
import {
  followInput,
  leagueSettingsInput,
  markRead,
  priceDisplayInput,
  readMarkerInput,
  setFollow,
  setLeagueSettings,
  setPriceDisplay,
} from '@/lib/viewer/actions'
import { reactionInput, setReaction } from '@/lib/reactions/actions'
import {
  myReactionsInput,
  readItemReactions,
  readMyReactions,
} from '@/lib/reactions/read'
import {
  cashOut,
  cashOutIdInput,
  cashOutInput,
  cashOutQuoteInput,
  predictionIdInput,
  quoteCashOut,
} from '@/lib/kalshi/cashOutQuote'
import {
  dropQuote,
  kalshiGuarded,
  readCashOut,
  sentCashOut,
} from '@/lib/kalshi/cashOutRun'
import {
  changeLineup,
  lineupChangeIdInput,
  lineupChangeInput,
  lineupInput,
  readLineup,
  readLineupChange,
  sentLineupChange,
} from '@/lib/fantasy/lineupChanges'
import { moveInput, moveOptions, sendMove } from '@/lib/fantasy/rosterMoves'
import { readAvailablePlayers } from '@/lib/fantasy/availableRead'
import { readBigNights } from '@/lib/fantasy/bigNightRead'
import { availableView, availableViewInput } from '@/lib/fantasy/availableView'
import { readTrading } from '@/lib/agents/trading'
import {
  approveProposal,
  decidedProposal,
  proposalIdInput,
  rejectProposal,
} from '@/lib/agents/decide'
import { fantasyLeagues } from '@/lib/db/schema'
import { sealer } from '@/lib/sealed/keys'
import {
  readKalshiConnection,
  readPredictionRecord,
  readPredictions,
} from '@/lib/kalshi/read'
import {
  readEspnConnection,
  readFantasyLeague,
  readFantasyLeagues,
  readSleeperConnection,
} from '@/lib/fantasy/read'

export const API_V1_PREFIX = '/api/v1'

/** What a route's handler is given. */
export interface Call {
  ctx: ViewerContext
  url: URL
  /** The path's captured segments, decoded. */
  params: Array<string>
  /** A POST's JSON body ({} when empty). */
  body: unknown
  /** The native app acting, for the record (null for a session's reads). */
  device: Device | null
  /** The iPhone app's build, when that's what's asking. */
  build: string | null
  /** What this caller may do. */
  allowed: ReadonlyArray<TokenScope>
  /** The client sent `Prefer: return=representation` (RFC 7240). */
  representation: boolean
}

export interface Route {
  method: 'GET' | 'POST'
  pattern: RegExp
  /** What the caller's token must hold (a session holds every read). */
  scope: TokenScope
  /** Its answer; undefined answers 204. */
  handle: (call: Call) => unknown
  /**
   * A POST's record (the cash out, the proposal) once its action has
   * happened, as it stands; undefined if it hasn't. A retry after a run
   * that never answered gets this rather than running again.
   */
  record?: (call: Call) => Promise<unknown>
  /** Not counted against the token's requests a minute. */
  unlimited?: true
  /** Headers on its answer (a deprecated route's `Deprecation` and `Sunset`). */
  headers?: Record<string, string>
}

const get = (
  pattern: RegExp,
  handle: Route['handle'],
  scope: TokenScope = 'read',
): Route => ({ method: 'GET', pattern, scope, handle })
const post = (
  pattern: RegExp,
  scope: TokenScope,
  handle: Route['handle'],
  record?: Route['record'],
): Route => ({ method: 'POST', pattern, scope, handle, record })

/** What each scope is called on the Agents page, for a 403's message. */
const SCOPE_SWITCH: Record<TokenScope, string> = {
  read: 'Sign in to the app again.',
  account: 'Sign in to the app again.',
  trade: 'Switch on “Can cash out” for this device on the Agents page.',
  roster:
    'Switch on “Can make roster moves” for this device on the Agents page.',
}

/**
 * `/me` is deprecated for `/viewer` (docs/adr/0013, "Deprecations"): kept
 * for Mac builds already installed (16 and before boot from it) until its
 * Sunset, and said so on every answer (RFC 9745's `Deprecation`, RFC 8594's
 * `Sunset`, a `Link` to its successor).
 */
export const ME_DEPRECATION = {
  deprecation: '@1796515200', // 2026-12-06: the Mac app moved to /viewer
  sunset: 'Mon, 01 Feb 2027 00:00:00 GMT',
  link: '</api/v1/viewer>; rel="successor-version"',
} as const

const ROUTES: Array<Route> = [
  // Deprecated: native Mac builds up to 16 boot from it; /viewer replaces it.
  {
    ...get(/^\/me$/, ({ ctx }) => readViewerState(ctx)),
    headers: ME_DEPRECATION,
  },
  get(/^\/viewer$/, async ({ ctx, device, allowed }) => {
    const [state, scopes] = await Promise.all([
      readViewerState(ctx),
      readScopeTabs(ctx),
    ])
    return viewerView(
      state,
      scopes,
      device && { name: device.name, scopes: [...allowed] },
    )
  }),
  get(/^\/timeline$/, ({ ctx, url }) =>
    readTimeline(
      noFollows(ctx, url),
      timelineInput.parse({
        sportsDay: param(url, 'sportsDay'),
        scope: param(url, 'scope'),
        includeRoutine: flag(param(url, 'includeRoutine')),
        before: param(url, 'before'),
      }),
      { withReactions: true },
    ),
  ),
  get(/^\/timeline\/scopes$/, ({ ctx }) => readScopeTabs(ctx)),
  get(/^\/timeline\/stakes$/, ({ ctx, url }) =>
    readTimelineStakes(
      ctx,
      timelineStakesInput.parse({ items: param(url, 'items') }),
    ),
  ),
  get(/^\/timeline\/changes$/, ({ ctx, url }) =>
    readTimelineChanges(
      noFollows(ctx, url),
      timelineChangesInput.parse({
        since: param(url, 'since'),
        scope: param(url, 'scope'),
        includeRoutine: flag(param(url, 'includeRoutine')),
        sportsDay: param(url, 'sportsDay'),
        limit: param(url, 'limit'),
      }),
    ),
  ),
  get(/^\/outlook$/, ({ ctx, url }) =>
    readOutlook(ctx, outlookInput.parse({ scope: param(url, 'scope') })),
  ),
  get(/^\/games$/, ({ ctx, url }) =>
    readGames(ctx, gamesInput.parse({ sportsDay: param(url, 'sportsDay') })),
  ),
  get(/^\/games\/lines$/, ({ ctx, url }) =>
    readGameLines(ctx, gameLinesInput.parse({ games: param(url, 'games') })),
  ),
  get(/^\/games\/([^/]+)$/, async ({ ctx, params: [gameId] }) => {
    const detail = await readGameDetail(ctx, gameDetailInput.parse({ gameId }))
    if (!detail) throw new UserError('No such Game', 404)
    return detail
  }),
  get(/^\/reactions$/, ({ ctx, url }) =>
    readMyReactions(
      ctx,
      myReactionsInput.parse({ before: param(url, 'before') }),
    ),
  ),
  get(/^\/predictions$/, ({ ctx }) => readPredictionsView(ctx)),
  get(
    /^\/predictions\/record$/,
    async ({ ctx }): Promise<z.output<typeof predictionRecordSchema>> => {
      const [connection, record] = await Promise.all([
        readKalshiConnection(ctx),
        readPredictionRecord(ctx),
      ])
      const linked = connection !== null
      return { linked, record: linked ? record : [] }
    },
  ),
  get(/^\/fantasy$/, ({ ctx }) => readFantasyView(ctx)),
  get(/^\/fantasy\/([^/]+)$/, async ({ ctx, params: [id] }) => {
    const page = id.length <= 300 ? await readFantasyLeague(ctx, id) : null
    if (!page) throw new UserError('No such Fantasy league', 404)
    return page
  }),

  // A league's Available players, browsed as the web's Players tab: a read
  // (ESPN or Sleeper while the Viewer looks), the adds a move picks from.
  get(/^\/fantasy\/([^/]+)\/players$/, async ({ ctx, url, params: [id] }) => {
    const input = availableViewInput.parse({
      q: param(url, 'q'),
      position: param(url, 'position'),
      who: param(url, 'who'),
      span: param(url, 'span'),
      sort: param(url, 'sort'),
      flipped: param(url, 'flipped'),
      offset: param(url, 'offset'),
      limit: param(url, 'limit'),
    })
    const row = await viewerLeague(ctx, id)
    const available = row
      ? await readAvailablePlayers(ctx, row, input.who)
      : null
    if (!row || !available) throw new UserError('No such Fantasy league', 404)
    return availableView(row.sport, row.provider, available, input)
  }),

  // ─── account: the Viewer's own Follows, Reactions, Read Marker, order ───
  post(/^\/follows$/, 'account', ({ ctx, body }) =>
    setFollow(ctx, followInput.parse(body)),
  ),
  // 204 as before; the item's Reactions after the change (200) when asked
  // for with `Prefer: return=representation`.
  post(/^\/reactions$/, 'account', async ({ ctx, body, representation }) => {
    const input = reactionInput.parse(body)
    await setReaction(ctx, input)
    if (representation)
      return readItemReactions(ctx.db, ctx.viewer.id, input.itemId)
  }),
  post(/^\/read-marker$/, 'account', ({ ctx, body }) =>
    markRead(ctx, readMarkerInput.parse(body)),
  ),
  post(/^\/league-order$/, 'account', ({ ctx, body }) =>
    setLeagueSettings(ctx, leagueSettingsInput.parse(body)),
  ),
  post(/^\/price-display$/, 'account', ({ ctx, body }) =>
    setPriceDisplay(ctx, priceDisplayInput.parse(body)),
  ),

  // Signing out needs no more than being signed in. A retry whose first try
  // worked gets a 401: the token is gone, which is what it asked for. It's
  // never too many requests: the token can do it once.
  {
    ...post(/^\/sign-out$/, 'read', async ({ ctx, device }) => {
      if (!device) return
      await revokeDevice(ctx.db, {
        tokenId: device.tokenId,
        viewerId: ctx.viewer.id,
      })
      await tellCard(ctx.env, ctx.viewer.id)
      await hangUp(ctx.env, { tokenId: device.tokenId })
    }),
    unlimited: true,
  },
  // Everything about the Viewer, and every sign-in, this one too: so as for
  // signing out, a retry's 401 means the first try worked (docs/adr/0024).
  {
    ...post(/^\/account\/delete$/, 'account', async ({ ctx, body }) => {
      deleteAccountInput.parse(body)
      await deleteAccount(ctx)
    }),
    unlimited: true,
  },

  // ─── trade: cash out (docs/adr/0012), Agents' proposals (0008) ──────────
  // Input is parsed before kalshiGuarded, which calls whatever fails inside
  // it Kalshi's trouble.
  post(
    /^\/predictions\/([^/]+)\/cash-out\/quote$/,
    'trade',
    ({ ctx, params: [id], body, device }) => {
      const predictionId = predictionIdInput.parse(id)
      const input = cashOutQuoteInput.parse(body)
      return kalshiGuarded(ctx.env, 'quote', ctx.viewer.id, () =>
        quoteCashOut(ctx.env, ctx.viewer.id, predictionId, input, device),
      )
    },
  ),
  post(
    /^\/predictions\/([^/]+)\/cash-out$/,
    'trade',
    ({ ctx, params: [id], body, device }) => {
      const predictionId = predictionIdInput.parse(id)
      const input = cashOutInput.parse(body)
      return kalshiGuarded(ctx.env, 'sell', ctx.viewer.id, () =>
        cashOut(ctx.env, ctx.viewer.id, predictionId, input, device),
      )
    },
    async ({ ctx, body }) => {
      const input = cashOutInput.safeParse(body)
      return input.success
        ? sentCashOut(ctx.env, ctx.viewer.id, input.data.cashOutId)
        : undefined
    },
  ),
  get(
    /^\/cash-outs\/([^/]+)$/,
    ({ ctx, params: [id] }) => {
      const cashOutId = cashOutIdInput.parse(id)
      return kalshiGuarded(ctx.env, 'read', ctx.viewer.id, () =>
        readCashOut(ctx.env, ctx.viewer.id, cashOutId),
      )
    },
    'trade',
  ),
  post(/^\/cash-outs\/([^/]+)\/cancel$/, 'trade', ({ ctx, params: [id] }) => {
    const cashOutId = cashOutIdInput.parse(id)
    return kalshiGuarded(ctx.env, 'drop', ctx.viewer.id, () =>
      dropQuote(ctx.env, ctx.viewer.id, cashOutId),
    )
  }),
  get(/^\/trades$/, ({ ctx }) => readTrading(ctx.db, ctx.viewer.id), 'trade'),
  post(
    /^\/trades\/([^/]+)\/approve$/,
    'trade',
    ({ ctx, params: [id], device }) =>
      approveProposal(
        ctx.env,
        ctx.db,
        ctx.viewer.id,
        proposalIdInput.parse({ id }).id,
        device,
      ),
    ({ ctx, params: [id] }) => decidedProposal(ctx.db, ctx.viewer.id, id),
  ),
  post(
    /^\/trades\/([^/]+)\/reject$/,
    'trade',
    async ({ ctx, params: [id], device }) =>
      (await rejectProposal(
        ctx.db,
        ctx.viewer.id,
        proposalIdInput.parse({ id }).id,
        device,
      )) ?? null,
    ({ ctx, params: [id] }) => decidedProposal(ctx.db, ctx.viewer.id, id),
  ),

  // ─── roster: ESPN roster moves (docs/adr/0010) ──────────────────────────
  get(
    /^\/fantasy\/([^/]+)\/moves$/,
    async ({ ctx, params: [id] }) => {
      const row = await viewerLeague(ctx, id)
      const options = row
        ? await moveOptions(ctx.env, ctx.viewer.id, row)
        : null
      if (!options) throw new UserError('No such ESPN league', 404)
      return options
    },
    'roster',
  ),
  post(
    /^\/fantasy\/([^/]+)\/moves$/,
    'roster',
    async ({ ctx, params: [id], body, device }) => {
      const row = await viewerLeague(ctx, id)
      if (!row) throw new UserError('League not found.', 404)
      return sendMove(ctx.env, ctx.viewer.id, row, {
        ...moveInput.parse(body),
        device,
      })
    },
  ),

  // ─── The Lineup (docs/adr/0010, "Lineups") ──────────────────────────────
  get(/^\/fantasy\/([^/]+)\/lineup$/, async ({ ctx, url, params: [id] }) => {
    const input = lineupInput.parse({ period: param(url, 'period') })
    const row = await viewerLeague(ctx, id)
    const lineup = row
      ? await readLineup(ctx.env, ctx.viewer.id, row, input.period)
      : null
    if (!lineup) throw new UserError('No such ESPN league', 404)
    return lineup
  }),
  post(
    /^\/fantasy\/([^/]+)\/lineup$/,
    'roster',
    async ({ ctx, params: [id], body, device }) => {
      const input = lineupChangeInput.parse(body)
      const row = await viewerLeague(ctx, id)
      if (!row) throw new UserError('No such ESPN league', 404)
      return changeLineup(ctx.env, ctx.viewer.id, row, { ...input, device })
    },
    async ({ ctx, body }) => {
      const input = lineupChangeInput.safeParse(body)
      return input.success
        ? sentLineupChange(ctx.env, ctx.viewer.id, input.data.changeId)
        : undefined
    },
  ),
  get(
    /^\/fantasy\/([^/]+)\/lineup\/changes\/([^/]+)$/,
    async ({ ctx, params: [id, change] }) => {
      const changeId = lineupChangeIdInput.parse(change)
      const row = await viewerLeague(ctx, id)
      const found =
        row && (await readLineupChange(ctx.env, ctx.viewer.id, row, changeId))
      if (!found) throw new UserError('No such lineup change', 404)
      return found
    },
    'roster',
  ),

  // Connecting Kalshi, ESPN and Sleeper from the app (docs/adr/0022).
  ...CONNECTION_ROUTES,
  // Sharp, a Prediction's odds, the Record, Fantasy extras, Who Has?.
  ...EXTRA_ROUTES,
  // ─── Entity screens: Plays, Players, Teams, Follows search, Alerts ──────
  // (No pattern overlaps the routes above, so their order doesn't matter.)
  ...ENTITY_ROUTES,
]

/** One of the Viewer's Fantasy leagues, by its id. */
async function viewerLeague({ db, viewer }: ViewerContext, id: string) {
  if (id.length > 300) return undefined
  const s = await sealer(db, viewer.id)
  return s.maybe(
    fantasyLeagues,
    await db
      .select()
      .from(fantasyLeagues)
      .where(
        and(
          s.is(fantasyLeagues.id, id),
          eq(fantasyLeagues.viewerId, viewer.id),
        ),
      )
      .get(),
  )
}

/** The Predictions screen's main view: the Kalshi link and Predictions. */
async function readPredictionsView(
  ctx: ViewerContext,
): Promise<z.output<typeof predictionsSchema>> {
  const [connection, made] = await Promise.all([
    readKalshiConnection(ctx),
    readPredictions(ctx),
  ])
  return {
    linked: connection !== null,
    connection,
    predictions: connection ? made : [],
  }
}

/** The Fantasy screen: the ESPN and Sleeper links, and every league. */
async function readFantasyView(
  ctx: ViewerContext,
): Promise<z.output<typeof fantasySchema>> {
  const [espn, sleeper, leagues, bigNights] = await Promise.all([
    readEspnConnection(ctx),
    readSleeperConnection(ctx),
    readFantasyLeagues(ctx),
    readBigNights(ctx),
  ])
  return {
    linked: espn !== null || sleeper !== null,
    espn,
    sleeper,
    leagues,
    bigNights,
  }
}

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

/** The session cookie only reads over /api/v1 (permission). */
const READ_ONLY: ReadonlyArray<TokenScope> = ['read']

/** The largest POST body taken. */
const MAX_BODY_BYTES = 16_384

export async function serveApiV1(
  request: Request,
  env: CloudflareEnv,
): Promise<Response> {
  const url = new URL(request.url)
  const path = url.pathname.slice(API_V1_PREFIX.length) || '/'
  const matches = ROUTES.flatMap((route) => {
    const m = route.pattern.exec(path)
    return m ? [{ route, m }] : []
  })
  if (matches.length === 0)
    return apiError(404, 'not_found', 'No such endpoint')
  const match = matches.find((x) => x.route.method === request.method)
  if (!match) {
    const allow = [...new Set(matches.map((x) => x.route.method))].join(', ')
    return apiError(405, 'method_not_allowed', `Only ${allow} is served`, {
      allow,
    })
  }
  const { route, m } = match

  const auth = await authenticate(request, env)
  if (!auth.ok)
    return apiError(401, 'unauthorized', auth.message, UNAUTHORIZED_HEADERS)

  const refused = permission(auth, route)
  if (refused) return refused

  // An Agent's token shares its allowance with /mcp (docs/adr/0007), and a
  // native app's has a larger one with a cap on actions; the web app's
  // session isn't limited, as its server functions aren't. A counter that
  // can't be reached lets the request through.
  if (auth.via === 'token' && !route.unlimited) {
    const allowance =
      auth.caller.kind !== 'device'
        ? 'agent'
        : route.method === 'POST'
          ? 'device-action'
          : 'device'
    const wait = await rateLimit(env, auth.caller, allowance).catch(
      async (error: unknown) => {
        await reportError(env, 'api', error, { step: 'rate-limit' })
        return 0
      },
    )
    if (wait > 0) {
      return apiError(
        429,
        'rate_limited',
        `Too many requests: at most ${allowance === 'agent' ? MCP_REQUESTS_PER_MINUTE : DEVICE_REQUESTS_PER_MINUTE} a minute per token${allowance === 'device-action' ? `, ${DEVICE_ACTIONS_PER_MINUTE} of them actions` : ''}. Try again in ${wait} seconds.`,
        { 'retry-after': String(wait) },
      )
    }
  }

  let params: Array<string>
  try {
    params = m.slice(1).map(decoded)
  } catch (error) {
    return errorResponse(error, env, url, auth.viewer.id)
  }
  const ctx: ViewerContext = { db: dbFromD1(env.DB), env, viewer: auth.viewer }
  const device =
    auth.via === 'token' && auth.caller.kind === 'device'
      ? { tokenId: auth.caller.tokenId, name: auth.caller.agentName }
      : null
  const build = appBuild(request.headers.get('user-agent'))
  const allowed = auth.via === 'token' ? apiScopes(auth.caller) : READ_ONLY

  if (route.method === 'GET') {
    try {
      return answer(
        await route.handle({
          ctx,
          url,
          params,
          body: {},
          device,
          build,
          allowed,
          representation: false,
        }),
        route.headers,
      )
    } catch (error) {
      return errorResponse(error, env, url, auth.viewer.id)
    }
  }

  // A POST: only a device token gets here (permission). Once per key.
  const tokenId = (auth as Extract<Authenticated, { via: 'token' }>).caller
    .tokenId
  const key = request.headers.get('idempotency-key')?.trim() ?? ''
  if (!IDEMPOTENCY_KEY.test(key)) {
    return apiError(
      400,
      'bad_request',
      'Idempotency-Key: send a fresh key (8–200 of A–Z a–z 0–9 _ . : -, a UUID will do) with each action, and the same one when you retry it.',
    )
  }
  const text = await request.text()
  if (text.length > MAX_BODY_BYTES)
    return apiError(400, 'bad_request', 'Request body too large')
  let body: unknown = {}
  if (text.trim()) {
    try {
      body = JSON.parse(text)
    } catch {
      return apiError(400, 'bad_request', 'Request body: not JSON')
    }
  }
  const representation = prefersRepresentation(request.headers)
  const claim = await claimKey(ctx.db, {
    tokenId,
    viewerId: auth.viewer.id,
    key,
    // The answer's shape depends on Prefer, so a retry must send the same.
    request: `POST ${url.pathname}${representation ? ' return=representation' : ''}`,
    bodyHash: await sha256(text),
  })
  const call: Call = {
    ctx,
    url,
    params,
    body,
    device,
    build,
    allowed,
    representation,
  }
  if (claim.kind === 'replay') {
    // A refusal kept for an action that has its record by now (a run cut
    // short, kept by an older build): the record as it stands, not the
    // refusal. A success is replayed as it was.
    const current =
      claim.status >= 400 ? await currentRecord(route, call, env) : undefined
    const status = current === undefined ? claim.status : 200
    return new Response(
      status === 204
        ? null
        : current === undefined
          ? claim.body
          : JSON.stringify(current),
      {
        status,
        headers: {
          'cache-control': 'no-store',
          'idempotent-replayed': 'true',
          ...(status === 204 ? {} : { 'content-type': 'application/json' }),
        },
      },
    )
  }
  if (claim.kind === 'busy') {
    return apiError(
      409,
      'idempotency_in_progress',
      'A request with this Idempotency-Key is still running. Retry with the same key in a moment.',
      { 'retry-after': '1' },
    )
  }
  if (claim.kind === 'mismatch') {
    return apiError(
      422,
      'idempotency_mismatch',
      'This Idempotency-Key was used for a different request. Use a fresh key for a new action.',
    )
  }
  // Taken over from a run that never answered: if its action got as far
  // as its record, that's the answer, and nothing runs (or sends) again.
  const before = claim.takeover
    ? await currentRecord(route, call, env)
    : undefined
  let response: Response
  let retryable = false
  if (before !== undefined) {
    response = answer(before)
  } else {
    try {
      response = answer(await route.handle(call))
    } catch (error) {
      retryable = error instanceof TryAgain
      response = await errorResponse(error, env, url, auth.viewer.id)
    }
    // The run taken over was only slow, and recorded the action under this
    // one (whose id guard refused it): its record is the answer.
    const after =
      claim.takeover && response.status >= 400
        ? await currentRecord(route, call, env)
        : undefined
    if (after !== undefined) {
      response = answer(after)
      retryable = false
    }
  }
  // Our own failure (a 500), or an upstream that didn't answer, hands the
  // key back, so a retry runs again (a takeover, above); the action's own
  // id still keeps it from being sent twice. Anything else, refusals
  // included (a bad request, price_moved, quote_expired), is the answer a
  // retry gets.
  try {
    if (response.status >= 500 || retryable)
      await releaseKey(ctx.db, tokenId, key)
    else
      await keepAnswer(
        ctx.db,
        { tokenId, key, viewerId: auth.viewer.id },
        response.status,
        await response.clone().text(),
      )
  } catch (error) {
    await reportError(env, 'api', error, { step: 'idempotency' })
  }
  return response
}

/** A POST's record, if its action has happened (never throws). */
async function currentRecord(
  route: Route,
  call: Call,
  env: CloudflareEnv,
): Promise<unknown> {
  if (!route.record) return undefined
  try {
    return await route.record(call)
  } catch (error) {
    await reportError(env, 'api', error, { step: 'idempotency-record' })
    return undefined
  }
}

/**
 * Whether this caller may use this route: reads need any credential; a
 * POST needs a device token holding the route's scope. An Agent's token
 * only reads here (its `trade` is for proposing over /mcp), and the
 * session cookie doesn't act over /api/v1 (the web app has its own server
 * functions, and this leaves no cookie-authenticated POST to forge).
 */
function permission(auth: Authenticated, route: Route): Response | null {
  if (!auth.ok) return null
  if (auth.via === 'session') {
    if (route.method === 'GET') return null
    return apiError(
      403,
      'forbidden',
      'Actions over /api/v1 take a native app’s device token.',
    )
  }
  const scopes: ReadonlyArray<TokenScope> = apiScopes(auth.caller)
  const acts = route.method === 'GET' || auth.caller.kind === 'device'
  if (acts && scopes.includes(route.scope)) return null
  if (auth.caller.kind !== 'device') {
    return apiError(
      403,
      'forbidden',
      'An Agent’s token reads /api/v1; actions are for a native app’s device token.',
    )
  }
  const body: ApiError = {
    error: {
      code: 'missing_scope',
      message: `This needs the \`${route.scope}\` scope. ${SCOPE_SWITCH[route.scope]}`,
      scope: route.scope,
    },
  }
  return Response.json(body, {
    status: 403,
    headers: { 'cache-control': 'no-store' },
  })
}

function answer(body: unknown, headers?: Record<string, string>): Response {
  if (body === undefined)
    return new Response(null, {
      status: 204,
      headers: { 'cache-control': 'no-store', ...headers },
    })
  return Response.json(body, {
    headers: { 'cache-control': 'no-store', ...headers },
  })
}

async function errorResponse(
  error: unknown,
  env: CloudflareEnv,
  url: URL,
  viewerId: string,
): Promise<Response> {
  if (error instanceof ZodError) {
    const issue = error.issues[0]
    const where = issue?.path.length ? `${issue.path.join('.')}: ` : ''
    return apiError(
      400,
      'bad_request',
      `${where}${issue?.message ?? 'Invalid request'}`,
    )
  }
  if (error instanceof TooSoon) {
    return apiError(429, 'rate_limited', error.message, {
      'retry-after': String(error.seconds),
    })
  }
  if (error instanceof PriceConflict) {
    return apiError(409, error.code, error.message)
  }
  if (error instanceof LineupConflict) {
    const body: ApiError = {
      error: { code: error.code, message: error.message },
    }
    return Response.json(body, {
      status: 409,
      headers: { 'cache-control': 'no-store' },
    })
  }
  if (error instanceof LandingChanged) {
    const body: ApiError = {
      error: {
        code: 'landing_changed',
        message: error.message,
        landsOn: error.landsOn,
      },
    }
    return Response.json(body, {
      status: 409,
      headers: { 'cache-control': 'no-store' },
    })
  }
  // An action's own id (a moveId) already used for something else.
  if (error instanceof UserError && error.status === 422) {
    return apiError(422, 'idempotency_mismatch', error.message)
  }
  if (error instanceof UserError) {
    return apiError(
      [401, 403, 404, 410].includes(error.status) ? error.status : 400,
      error.status === 401
        ? 'unauthorized'
        : error.status === 403
          ? 'forbidden'
          : error.status === 404 || error.status === 410
            ? 'not_found'
            : 'bad_request',
      error.message,
    )
  }
  await reportError(env, 'api', error, { path: url.pathname, viewerId })
  return apiError(500, 'internal', 'Something went wrong. Try again.')
}

/** `Prefer: return=representation` among the header's preferences. */
function prefersRepresentation(headers: Headers): boolean {
  return (headers.get('prefer') ?? '').split(',').some(
    (p) =>
      p
        .split(';')[0]
        .trim()
        .toLowerCase()
        .replace(/\s*=\s*/, '=') === 'return=representation',
  )
}

/**
 * `follows=` (Follows built on the client) was retired for `scope=`
 * (docs/adr/0013, "Deprecations"): say so, rather than quietly answering
 * for every League.
 */
function noFollows<T>(ctx: T, url: URL): T {
  if (url.searchParams.has('follows'))
    throw new UserError(
      'follows= is no longer taken: send scope= (docs/api-v1.md, "Scopes")',
    )
  return ctx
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
