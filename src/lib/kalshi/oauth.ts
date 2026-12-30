/**
 * "Sign in with Kalshi" (docs/adr/0022): OAuth 2.1 as a public client, with
 * PKCE, on Kalshi's own page. What we get can read the Viewer's portfolio
 * and nothing else: Kalshi has no scope here that trades or moves money.
 *
 * We're known to Kalshi by the address of CLIENT_PATH, a document we serve
 * (an OAuth Client ID Metadata Document), so there's no client secret. The
 * tokens are kept as one sealed value in the row a read-only key would use.
 * Server only.
 */

import { and, eq } from 'drizzle-orm'
import { KalshiError } from './client'
import { seal, unseal } from './vault'
import type { CloudflareEnv } from '@/lib/db'
import { dbFromD1 } from '@/lib/db'
import { kalshiAccounts } from '@/lib/db/schema'
import { withDeadline } from '@/lib/sources/pool'

/** Its answers name it, so another server's can't be passed off as one. */
export const KALSHI_ISSUER = 'https://api.elections.kalshi.com'
const AUTHORIZE = 'https://kalshi.com/oauth/authorize'
const TOKEN = `${KALSHI_ISSUER}/v1/oauth/token`
const REVOKE = `${KALSHI_ISSUER}/v1/oauth/revoke`
export const KALSHI_MCP = `${KALSHI_ISSUER}/mcp`
/** All we ever ask for. */
export const KALSHI_SCOPE = 'read::mcp_portfolio'

/** What Kalshi reads to know who's asking. */
export const CLIENT_PATH = '/native/kalshi/client.json'
/** Where Kalshi sends the Viewer back; it hands them on to the app. */
export const RETURN_PATH = '/native/kalshi/done'
/** The app's own address, which its sign-in sheet is waiting for. */
export const APP_RETURN = 'sportsline://native/kalshi'

const TIMEOUT_MS = 15_000
/** A token this close to running out is replaced first. */
const EARLY_MS = 120_000
/** One request replaces it; the rest wait this long for that one. */
const REFRESH_LEASE_MS = 20_000

/**
 * Whether Kalshi's sign-in can be offered: Kalshi has to be able to read
 * our document, so only at the real address, and only while it's switched
 * on (KALSHI_SIGN_IN).
 */
export function signInOffered(
  env: Pick<CloudflareEnv, 'CANONICAL_HOST' | 'KALSHI_SIGN_IN'>,
): boolean {
  return Boolean(env.CANONICAL_HOST) && env.KALSHI_SIGN_IN === 'on'
}

const origin = (env: Pick<CloudflareEnv, 'CANONICAL_HOST'>) =>
  `https://${env.CANONICAL_HOST ?? ''}`

/** Our document (CLIENT_PATH). */
export function clientDocument(env: Pick<CloudflareEnv, 'CANONICAL_HOST'>) {
  return {
    client_id: `${origin(env)}${CLIENT_PATH}`,
    client_name: 'Sportsline',
    client_uri: origin(env),
    redirect_uris: [`${origin(env)}${RETURN_PATH}`],
    grant_types: ['authorization_code', 'refresh_token'],
    response_types: ['code'],
    token_endpoint_auth_method: 'none',
    scope: KALSHI_SCOPE,
  }
}

/** The document, or the way back to the app. Neither needs a sign-in. */
export function serveKalshiReturn(url: URL, env: CloudflareEnv): Response {
  if (url.pathname === CLIENT_PATH)
    return signInOffered(env)
      ? Response.json(clientDocument(env), {
          headers: { 'cache-control': 'public, max-age=300' },
        })
      : new Response('Not found', { status: 404 })
  // Only what the app checks goes on; it finishes with its own token, so a
  // code is no use to whoever else might be sent here.
  const on = new URLSearchParams()
  for (const name of ['code', 'state', 'error', 'iss']) {
    const value = url.searchParams.get(name)
    if (value !== null && value.length <= 4_000) on.set(name, value)
  }
  return new Response(null, {
    status: 302,
    headers: {
      location: `${APP_RETURN}?${on.toString()}`,
      'cache-control': 'no-store',
      'referrer-policy': 'no-referrer',
    },
  })
}

function base64url(bytes: Uint8Array): string {
  let bin = ''
  for (const b of bytes) bin += String.fromCharCode(b)
  return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
}

/** 32 random bytes. */
export function secret(): string {
  return base64url(crypto.getRandomValues(new Uint8Array(32)))
}

/** The page the Viewer signs in on. */
export async function authorizeUrl(
  env: Pick<CloudflareEnv, 'CANONICAL_HOST'>,
  { state, verifier }: { state: string; verifier: string },
): Promise<string> {
  const client = clientDocument(env)
  const hash = await crypto.subtle.digest(
    'SHA-256',
    new TextEncoder().encode(verifier),
  )
  const url = new URL(AUTHORIZE)
  url.search = new URLSearchParams({
    response_type: 'code',
    client_id: client.client_id,
    redirect_uri: client.redirect_uris[0],
    scope: KALSHI_SCOPE,
    state,
    code_challenge: base64url(new Uint8Array(hash)),
    code_challenge_method: 'S256',
    resource: KALSHI_MCP,
  }).toString()
  return url.toString()
}

export interface KalshiTokens {
  access: string
  /** Null when Kalshi gave none: it's over when `access` is. */
  refresh: string | null
  /** When `access` runs out, in ms; null when Kalshi doesn't say. */
  expiresAt: number | null
  /** Being replaced since, in ms: by one request at a time. */
  refreshingAt?: number
}

/** Kalshi won't take the sign-in any more: only the Viewer can fix it. */
export class SignInOver extends KalshiError {
  constructor() {
    super(401, 'Kalshi 401: the sign-in has ended')
  }
}

async function tokenRequest(
  form: Record<string, string>,
  now: number,
): Promise<KalshiTokens> {
  return withDeadline(TIMEOUT_MS, async (signal) => {
    const res = await fetch(TOKEN, {
      method: 'POST',
      headers: {
        accept: 'application/json',
        'content-type': 'application/x-www-form-urlencoded',
      },
      body: new URLSearchParams({ ...form, resource: KALSHI_MCP }).toString(),
      // A redirect would send the code or token somewhere else.
      redirect: 'manual',
      signal,
    })
    if (!res.ok) {
      const said = (await res.json().catch(() => null)) as {
        error?: unknown
      } | null
      // Only OAuth's own word for it: nothing else from the answer is kept.
      const why = typeof said?.error === 'string' ? said.error.slice(0, 60) : ''
      if (why === 'invalid_grant') throw new SignInOver()
      throw new KalshiError(
        res.status,
        `Kalshi ${res.status} at sign-in: ${why}`,
      )
    }
    const got = (await res.json()) as {
      access_token?: unknown
      refresh_token?: unknown
      expires_in?: unknown
      scope?: unknown
    }
    if (typeof got.access_token !== 'string' || !got.access_token)
      throw new KalshiError(502, 'Kalshi gave no access token')
    // Never keep more than we asked for.
    if (
      typeof got.scope === 'string' &&
      got.scope.split(/\s+/).some((s) => s && !s.startsWith('read::'))
    )
      throw new KalshiError(502, 'Kalshi gave more than read access')
    const seconds = Number(got.expires_in)
    return {
      access: got.access_token,
      refresh: typeof got.refresh_token === 'string' ? got.refresh_token : null,
      expiresAt: seconds > 0 ? now + seconds * 1000 : null,
    }
  })
}

/** Trade the one-use code for the Viewer's tokens. */
export function redeemCode(
  env: Pick<CloudflareEnv, 'CANONICAL_HOST'>,
  { code, verifier }: { code: string; verifier: string },
  now = Date.now(),
): Promise<KalshiTokens> {
  const client = clientDocument(env)
  return tokenRequest(
    {
      grant_type: 'authorization_code',
      code,
      code_verifier: verifier,
      client_id: client.client_id,
      redirect_uri: client.redirect_uris[0],
    },
    now,
  )
}

/** Tell Kalshi we're done with it. Best effort: ours is deleted regardless. */
export async function revokeTokens(
  env: Pick<CloudflareEnv, 'CANONICAL_HOST'>,
  tokens: KalshiTokens,
): Promise<void> {
  await withDeadline(TIMEOUT_MS, (signal) =>
    fetch(REVOKE, {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({
        token: tokens.refresh ?? tokens.access,
        token_type_hint: tokens.refresh ? 'refresh_token' : 'access_token',
        client_id: clientDocument(env).client_id,
      }).toString(),
      redirect: 'manual',
      signal,
    }),
  ).catch(() => undefined)
}

const context = (viewerId: string) =>
  ({ purpose: 'kalshi-sign-in', viewerId }) as const

export function sealTokens(
  env: Pick<CloudflareEnv, 'KALSHI_ENCRYPTION_KEY'>,
  viewerId: string,
  tokens: KalshiTokens,
) {
  return seal(
    env.KALSHI_ENCRYPTION_KEY,
    JSON.stringify(tokens),
    context(viewerId),
  )
}

type Row = Pick<
  typeof kalshiAccounts.$inferSelect,
  'keyType' | 'keyCiphertext' | 'keyIv'
>

export async function openTokens(
  env: Pick<CloudflareEnv, 'KALSHI_ENCRYPTION_KEY'>,
  viewerId: string,
  row: Row,
): Promise<KalshiTokens> {
  return JSON.parse(
    await unseal(
      env.KALSHI_ENCRYPTION_KEY,
      { ciphertext: row.keyCiphertext, iv: row.keyIv },
      context(viewerId),
    ),
  ) as KalshiTokens
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))

/**
 * The Viewer's access token, replaced first when it's about to run out;
 * null when they didn't connect by signing in. A refresh token may work
 * only once, so one request at a time replaces it: it claims the row by
 * writing over the exact value it read, and the others wait for its result.
 */
export async function accessToken(
  env: Pick<CloudflareEnv, 'DB' | 'KALSHI_ENCRYPTION_KEY' | 'CANONICAL_HOST'>,
  viewerId: string,
  wait: (ms: number) => Promise<unknown> = sleep,
): Promise<string | null> {
  const db = dbFromD1(env.DB)
  for (let tries = 0; tries < 30; tries++) {
    const row = await db
      .select({
        keyType: kalshiAccounts.keyType,
        keyCiphertext: kalshiAccounts.keyCiphertext,
        keyIv: kalshiAccounts.keyIv,
      })
      .from(kalshiAccounts)
      .where(eq(kalshiAccounts.viewerId, viewerId))
      .get()
    if (!row || row.keyType !== 'sign-in') return null
    const tokens = await openTokens(env, viewerId, row)
    const now = Date.now()
    if (tokens.expiresAt === null || tokens.expiresAt - EARLY_MS > now)
      return tokens.access
    if (!tokens.refresh) {
      if (tokens.expiresAt > now) return tokens.access
      throw new SignInOver()
    }
    if (tokens.refreshingAt && now - tokens.refreshingAt < REFRESH_LEASE_MS) {
      await wait(1_000)
      continue
    }
    const put = async (from: string, next: KalshiTokens) => {
      const sealed = await sealTokens(env, viewerId, next)
      const done = await db
        .update(kalshiAccounts)
        .set({ keyCiphertext: sealed.ciphertext, keyIv: sealed.iv })
        .where(
          and(
            eq(kalshiAccounts.viewerId, viewerId),
            eq(kalshiAccounts.keyCiphertext, from),
          ),
        )
        .returning({ id: kalshiAccounts.viewerId })
      return done.length > 0 ? sealed.ciphertext : null
    }
    const mine = await put(row.keyCiphertext, { ...tokens, refreshingAt: now })
    if (!mine) continue
    let next: KalshiTokens
    try {
      next = await tokenRequest(
        {
          grant_type: 'refresh_token',
          refresh_token: tokens.refresh,
          client_id: clientDocument(env).client_id,
        },
        now,
      )
    } catch (error) {
      // Hand it back, so the next request can try.
      await put(mine, tokens)
      throw error
    }
    await put(mine, { ...next, refresh: next.refresh ?? tokens.refresh })
    return next.access
  }
  throw new KalshiError(503, 'Kalshi’s sign-in is being renewed')
}
