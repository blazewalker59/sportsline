/**
 * `/api/v1/connections` (docs/adr/0022, docs/api-v1.md): the Viewer's
 * Kalshi, ESPN and Sleeper, connected and disconnected from the app. Each
 * runs the web's own code. Every answer is the same: how all three stand
 * now, in words the app can act on, never a key, a cookie or a token.
 *
 * All take `account`. Connecting only ever adds reading: what can sell or
 * change a roster stays where the web keeps it, off until switched on.
 */

import { eq } from 'drizzle-orm'
import type { Route } from './v1'
import type { connectionsSchema } from './schemasExtras'
import type { z } from 'zod'
import type { ViewerContext } from '@/lib/viewer/context'
import {
  espnAccounts,
  fantasyLeagues,
  kalshiAccounts,
  kalshiTradeKeys,
  sleeperAccounts,
} from '@/lib/db/schema'
import {
  connectEspnAs,
  connectSleeperAs,
  espnConnectInput,
  forgetEspn,
  forgetSleeper,
  profileOf,
  sleeperConnectInput,
} from '@/lib/fantasy/connect'
import { addLeagueAs, leagueAddInput } from '@/lib/fantasy/addLeague'
import {
  disconnectKalshiAs,
  finishKey,
  finishSignIn,
  kalshiKeyFinishInput,
  kalshiSignInFinishInput,
  startKey,
  startSignIn,
} from '@/lib/kalshi/connect'
import { byText } from '@/lib/fantasy/leagueRow'
import { signInOffered } from '@/lib/kalshi/oauth'
import { sealer } from '@/lib/sealed/keys'

type State = 'ok' | 'reconnect' | 'trouble'

/**
 * Whether only the Viewer can put it right. Kalshi says so with a 401 or a
 * 403; ESPN only with a 401 (its 403s come in bursts that pass), which its
 * sync has words for.
 */
function stateOf(
  row: { status: 'ok' | 'error'; lastError: string | null },
  over: RegExp,
): State {
  if (row.status === 'ok') return 'ok'
  return over.test(row.lastError ?? '') ? 'reconnect' : 'trouble'
}

export async function readConnections({
  db,
  env,
  viewer,
}: ViewerContext): Promise<z.output<typeof connectionsSchema>> {
  const s = await sealer(db, viewer.id)
  const [kalshi, trade, espn, linked, listed] = await Promise.all([
    db
      .select({
        keyType: kalshiAccounts.keyType,
        status: kalshiAccounts.status,
        lastError: kalshiAccounts.lastError,
        syncedAt: kalshiAccounts.syncedAt,
      })
      .from(kalshiAccounts)
      .where(eq(kalshiAccounts.viewerId, viewer.id))
      .get(),
    db
      .select({ id: kalshiTradeKeys.viewerId })
      .from(kalshiTradeKeys)
      .where(eq(kalshiTradeKeys.viewerId, viewer.id))
      .get(),
    db
      .select({
        status: espnAccounts.status,
        lastError: espnAccounts.lastError,
        syncedAt: espnAccounts.syncedAt,
        movesEnabled: espnAccounts.movesEnabled,
        found: espnAccounts.found,
      })
      .from(espnAccounts)
      .where(eq(espnAccounts.viewerId, viewer.id))
      .get(),
    db
      .select({
        viewerId: sleeperAccounts.viewerId,
        username: sleeperAccounts.username,
        status: sleeperAccounts.status,
        lastError: sleeperAccounts.lastError,
        syncedAt: sleeperAccounts.syncedAt,
      })
      .from(sleeperAccounts)
      .where(eq(sleeperAccounts.viewerId, viewer.id))
      .get(),
    db
      .select({
        id: fantasyLeagues.id,
        provider: fantasyLeagues.provider,
        sport: fantasyLeagues.sport,
        name: fantasyLeagues.name,
        teamName: fantasyLeagues.teamName,
        enabled: fantasyLeagues.enabled,
      })
      .from(fantasyLeagues)
      .where(eq(fantasyLeagues.viewerId, viewer.id)),
  ])
  const sleeper = s.maybe(sleeperAccounts, linked)
  const leagues = s
    .opened(fantasyLeagues, listed)
    .sort((a, b) => byText(a.sport, b.sport) || byText(a.name, b.name))
  return {
    kalshi: kalshi
      ? {
          state: stateOf(kalshi, /Kalshi 40[13]\b/),
          syncedAt: kalshi.syncedAt,
          way: kalshi.keyType === 'sign-in' ? 'sign-in' : 'key',
          tradeKey: trade !== undefined,
        }
      : null,
    espn: espn
      ? {
          state: stateOf(espn, /signed this session out/),
          syncedAt: espn.syncedAt,
          movesEnabled: espn.movesEnabled,
          profile: profileOf(espn.found),
        }
      : null,
    sleeper: sleeper
      ? {
          state: stateOf(sleeper, /$^/),
          syncedAt: sleeper.syncedAt,
          username: sleeper.username,
        }
      : null,
    leagues,
    addsLeagues: true,
    reconnects: true,
    kalshiWays: signInOffered(env) ? ['sign-in', 'key'] : ['key'],
  }
}

const post = (pattern: RegExp, handle: Route['handle']): Route => ({
  method: 'POST',
  pattern,
  scope: 'account',
  handle,
})

/** Do it, then say how things stand. */
const then =
  (act: (call: Parameters<Route['handle']>[0]) => Promise<unknown>) =>
  async (call: Parameters<Route['handle']>[0]) => {
    await act(call)
    return readConnections(call.ctx)
  }

export const CONNECTION_ROUTES: ReadonlyArray<Route> = [
  {
    method: 'GET',
    pattern: /^\/connections$/,
    scope: 'read',
    handle: ({ ctx }) => readConnections(ctx),
  },
  post(/^\/connections\/kalshi\/sign-in$/, ({ ctx }) => startSignIn(ctx)),
  post(
    /^\/connections\/kalshi\/sign-in\/finish$/,
    then(({ ctx, body }) =>
      finishSignIn(ctx, kalshiSignInFinishInput.parse(body)),
    ),
  ),
  post(/^\/connections\/kalshi\/key$/, ({ ctx }) => startKey(ctx)),
  post(
    /^\/connections\/kalshi\/key\/finish$/,
    then(({ ctx, body }) => finishKey(ctx, kalshiKeyFinishInput.parse(body))),
  ),
  post(
    /^\/connections\/espn$/,
    then(({ ctx, body }) =>
      connectEspnAs(ctx, espnConnectInput.parse(body), { sure: true }),
    ),
  ),
  post(
    /^\/connections\/sleeper$/,
    then(({ ctx, body }) =>
      connectSleeperAs(ctx, sleeperConnectInput.parse(body)),
    ),
  ),
  post(
    /^\/connections\/leagues$/,
    then(({ ctx, body }) => addLeagueAs(ctx, leagueAddInput.parse(body))),
  ),
  post(
    /^\/connections\/kalshi\/disconnect$/,
    then(({ ctx }) => disconnectKalshiAs(ctx)),
  ),
  post(
    /^\/connections\/espn\/disconnect$/,
    then(({ ctx }) => forgetEspn(ctx)),
  ),
  post(
    /^\/connections\/sleeper\/disconnect$/,
    then(({ ctx }) => forgetSleeper(ctx)),
  ),
]
