/**
 * Reading the Viewer's Kalshi, ESPN and Sleeper accounts now, because they
 * asked (the web's "Sync now", an app's pull to refresh), rather than when
 * their ViewerSync next would. Shared by the web's server functions and
 * `/api/v1` (docs/adr/0013). Each Viewer gets a few a minute across all
 * their devices, so asking can't run up calls to their accounts. Server
 * only.
 */

import { isTransient } from './pacing'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { Refresh } from '@/lib/agents/rateLimit'
import type { ViewerContext } from '@/lib/viewer/context'
import { EspnError } from '@/lib/fantasy/client'
import { discoverConnectedLeagues } from '@/lib/fantasy/discoverNow'
import { SleeperError } from '@/lib/fantasy/sleeper/client'
import { syncAccount as syncSleeper } from '@/lib/fantasy/sleeper/sync'
import { syncAccount as syncEspn } from '@/lib/fantasy/sync'
import { KalshiError } from '@/lib/kalshi/client'
import { findCashOut } from '@/lib/kalshi/cashOutRun'
import { readKalshiConnection } from '@/lib/kalshi/read'
import { refreshPrices, syncAccount as syncKalshi } from '@/lib/kalshi/sync'
import { reportError } from '@/lib/ops/errors'
import { TooSoon, TryAgain, UserError } from '@/lib/userError'

/** Count it, or say how long to wait. A counter that's down lets it by. */
async function allow(
  env: CloudflareEnv,
  viewerId: string,
  what: Refresh,
  saleId?: string,
): Promise<void> {
  let wait = 0
  try {
    wait = await env.VIEWER_SYNC.get(
      env.VIEWER_SYNC.idFromName(viewerId),
    ).hitRefresh(what, saleId)
  } catch (error) {
    await reportError(env, 'refresh', error, { viewerId, step: 'rate-limit' })
  }
  if (wait > 0) throw new TooSoon(wait)
}

/** `id` if it's a cash out of theirs that sold, else undefined. */
async function soldBy(
  env: CloudflareEnv,
  viewerId: string,
  id: string,
): Promise<string | undefined> {
  const sale = await findCashOut(env, viewerId, id)
  return sale?.status === 'filled' || sale?.status === 'partial'
    ? id
    : undefined
}

/**
 * Their Predictions and those markets' prices, from Kalshi. After a cash
 * out (`cashOutId`), it isn't held back by the refreshes they've already
 * asked for: what they just sold would still be listed as theirs.
 */
export async function refreshPredictions(
  env: CloudflareEnv,
  viewerId: string,
  cashOutId?: string,
): Promise<{ open: number; settled: number }> {
  const sale = cashOutId && (await soldBy(env, viewerId, cashOutId))
  await allow(env, viewerId, 'predictions', sale || undefined)
  const counts = await syncKalshi(env, viewerId)
  // Only this Viewer's markets: never read with every Viewer's key.
  // Without them the Predictions are still current; each says how old its
  // price is (`pricedAt`).
  await refreshPrices(env, viewerId).catch((error: unknown) =>
    reportError(env, 'kalshi', error, { viewerId, step: 'prices' }),
  )
  return counts
}

/** What each connected Fantasy service answered. */
export interface FantasyRefresh {
  service: 'ESPN' | 'Sleeper'
  /** Leagues read, or why none were. */
  result: PromiseSettledResult<number>
}

/** Their Fantasy leagues, and any new ones, from ESPN and Sleeper. */
export async function refreshFantasy(
  env: CloudflareEnv,
  db: Database,
  viewerId: string,
): Promise<Array<FantasyRefresh>> {
  await allow(env, viewerId, 'fantasy')
  const connected = await discoverConnectedLeagues(env, db, viewerId)
  const [espn, sleeper] = await Promise.allSettled([
    connected.espn ? syncEspn(env, viewerId) : 0,
    connected.sleeper ? syncSleeper(env, viewerId) : 0,
  ])
  return [
    ...(connected.espn ? [{ service: 'ESPN' as const, result: espn }] : []),
    ...(connected.sleeper
      ? [{ service: 'Sleeper' as const, result: sleeper }]
      : []),
  ]
}

/** Said to the Viewer when a service itself is the trouble, else as it was. */
function asTheirs(error: unknown, service: string): unknown {
  if (error instanceof UserError) return error
  const status =
    error instanceof KalshiError ||
    error instanceof EspnError ||
    error instanceof SleeperError
      ? error.status
      : null
  // ESPN's 403s come in bursts that pass; only its 401 is the sign-in.
  if (status === 401 || (status === 403 && error instanceof KalshiError))
    return new UserError(
      `${service} no longer accepts this connection. Connect it again in the web app.`,
    )
  return status !== null || isTransient(error)
    ? new TryAgain(`${service} didn’t answer. Try again in a moment.`)
    : error
}

/** `POST /api/v1/predictions/sync` */
export async function syncPredictionsAs(ctx: ViewerContext): Promise<void> {
  if ((await readKalshiConnection(ctx)) === null)
    throw new UserError('Link Kalshi in the web app first.')
  try {
    await refreshPredictions(ctx.env, ctx.viewer.id)
  } catch (error) {
    throw asTheirs(error, 'Kalshi')
  }
}

/**
 * `POST /api/v1/fantasy/sync`: done if either service answered; the other's
 * trouble is on its connection (`/fantasy`).
 */
export async function syncFantasyAs({
  db,
  env,
  viewer,
}: ViewerContext): Promise<void> {
  const results = await refreshFantasy(env, db, viewer.id)
  if (results.length === 0)
    throw new UserError('Link ESPN or Sleeper in the web app first.')
  if (results.some((r) => r.result.status === 'fulfilled')) return
  const [{ service, result }] = results
  if (result.status === 'rejected') throw asTheirs(result.reason, service)
}
