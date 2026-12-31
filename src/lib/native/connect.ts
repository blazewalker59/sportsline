/**
 * "Sign in with browser" for the native apps (docs/adr/0013, "Native
 * sign-in" and "Phone sign-in"): flows in the shape of RFC 8252.
 *
 * The Mac app's, over loopback:
 *
 *   1. The app listens on 127.0.0.1:<port> and opens the system browser at
 *      `GET /native/connect?redirect=http://127.0.0.1:<port>/callback&state=<s>`
 *      (and optionally `&name=<device name>`).
 *   2. We check the redirect strictly (loopback, `/callback`, nothing
 *      else), keep the request in a signed, short-lived cookie, and send
 *      the browser straight into the web app's Google sign-in (Better
 *      Auth), with Google's account chooser shown every time.
 *   3. Google returns through Better Auth to `/native/connect/complete`,
 *      now with a fresh session for that Google account, the same Viewer
 *      the web app has. We mint a device token and 302 to
 *      `<redirect>?token=sl_…&state=<s>` (or `?error=…&state=<s>`).
 *
 * The iPhone app's: an iPhone app can't keep a listener while Google is on
 * screen, so it opens the system's sign-in sheet and is returned to at one
 * of PHONE_REDIRECTS. Any app could claim the second, so what comes back is
 * a one-use code, and only the app that began the sign-in can redeem it
 * (PKCE, RFC 7636): step 1 adds `&code_challenge=…&code_challenge_method=S256`,
 * step 3 returns `?code=…&state=<s>&end=1`, and the app sends the code with its
 * verifier to `POST /native/connect/token`, where the token is minted.
 *
 * There is no Sportsline consent page: the Google sign-in is the consent.
 * In its place, a pending request lives five minutes, completes once (its
 * id becomes the token's id), and only with a session made after it.
 */

import { and, asc, eq, isNull, ne, sql } from 'drizzle-orm'
import { appleOffered } from './appleApps'
import type { CloudflareEnv, Database } from '@/lib/db'
import { demoOffered } from '@/lib/demo/env'
import { createToken, hashToken } from '@/lib/agents/tokens'
import { getAuth } from '@/lib/auth/server'
import { NOT_INVITED } from '@/lib/auth/signUpList'
import { dbFromD1 } from '@/lib/db'
import { legalUrls } from '@/lib/legal/pages'
import { apiTokens, user, verification } from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'
import { hangUp } from '@/lib/live/liveSockets'
import { forgetPhone } from '@/lib/push/phones'
import { forgetCardPhone, tellCard } from '@/lib/liveCard/phones'

export const CONNECT_PATH = '/native/connect'
export const COMPLETE_PATH = '/native/connect/complete'
export const TOKEN_PATH = '/native/connect/token'
export const DONE_PATH = '/native/connect/done'
export const OPTIONS_PATH = '/native/connect/options'

/** How long a sign-in may take, from the app opening the browser. */
export const PENDING_MS = 5 * 60_000
/** How long the iPhone app has to redeem its code. */
export const CODE_MS = 60_000
/** Devices a Viewer has signed in at once; past it, the oldest is signed out. */
export const MAX_DEVICES = 10

const COOKIE = 'sl_native_connect'
const DEFAULT_NAME = 'Mac'

/**
 * Only the app's own loopback listener: `http`, `127.0.0.1` or
 * `localhost`, an explicit port, the path `/callback`, and nothing more
 * (no user info, query or fragment).
 */
const REDIRECT =
  /^http:\/\/(?:127\.0\.0\.1|localhost):([1-9]\d{0,4})\/callback$/

/**
 * Where the iPhone app is returned to: our own address, which iOS hands only
 * to the app it names (src/lib/native/appleAppSite.ts), or the app's scheme
 * where iOS can't confirm that. Matched whole, never as a pattern.
 */
export const PHONE_REDIRECTS: ReadonlyArray<string> = [
  `https://sportsline.dev${DONE_PATH}`,
  'sportsline://native/callback',
]

/** base64url of 32 bytes: a SHA-256 challenge, or one of our codes. */
const BYTES_32 = /^[\w-]{43}$/
/** RFC 7636's code verifier. */
const VERIFIER = /^[\w.~-]{43,128}$/

/** The app's own random value, echoed back: URL-safe, 8 to 256 chars. */
const STATE = /^[\w.~-]{8,256}$/

export function validRedirect(value: string | null): string | null {
  const match = value ? REDIRECT.exec(value) : null
  return match && Number(match[1]) <= 65_535 ? value : null
}

/** What a sign-in asked for, if it's one of the two flows exactly. */
function validTarget(
  redirect: string | null,
  challenge: string | null,
): { redirect: string; challenge?: string } | null {
  if (redirect && PHONE_REDIRECTS.includes(redirect)) {
    return challenge && BYTES_32.test(challenge)
      ? { redirect, challenge }
      : null
  }
  // The Mac's: no challenge, which would mean the flows were mixed up.
  const loopback = challenge === null ? validRedirect(redirect) : null
  return loopback ? { redirect: loopback } : null
}

interface Pending {
  /** Becomes the device token's id: the request completes once. */
  id: string
  redirect: string
  state: string
  name: string
  /** When it was made (ms). */
  at: number
  /** The iPhone app's PKCE challenge; absent for a Mac's sign-in. */
  challenge?: string
}

/** A code's `verification.value`. The code itself is kept only as a hash. */
interface IssuedCode {
  viewerId: string
  challenge: string
  stateHash: string
  name: string
  /** When the code stops working (ms); its row outlives it, below. */
  goodUntil: number
}

/** `verification.identifier`s; Better Auth's own start `auth-state:`. */
const codeKey = async (code: string) => `native-code:${await hashToken(code)}`

export async function serveNativeConnect(
  request: Request,
  env: CloudflareEnv,
): Promise<Response> {
  const url = new URL(request.url)
  if (url.pathname === TOKEN_PATH) return redeem(request, env)
  if (url.pathname === OPTIONS_PATH) return options(request, env, url)
  if (request.method !== 'GET') {
    return page(405, 'This page only opens from the Sportsline app.', {
      allow: 'GET',
    })
  }
  // iOS takes this redirect for the app, so it's rarely seen. The address
  // may hold a code: nothing in it is read, repeated or sent on.
  if (url.pathname === DONE_PATH) {
    return page(200, 'Return to the Sportsline app.', {
      'referrer-policy': 'no-referrer',
    })
  }
  try {
    return url.pathname === COMPLETE_PATH
      ? await complete(request, env, url)
      : await start(request, env, url)
  } catch (error) {
    await reportError(env, 'native-connect', error, { path: url.pathname })
    return page(500, 'Something went wrong. Try signing in from the app again.')
  }
}

/**
 * `GET /native/connect/options`: what an app's sign-in screen and Settings
 * can offer here, so nothing is shown that this server doesn't have. Read
 * signed out; says nothing about anyone.
 */
function options(request: Request, env: CloudflareEnv, url: URL): Response {
  if (request.method !== 'GET')
    return refusal(405, 'method_not_allowed', 'Only GET is served', {
      allow: 'GET',
    })
  return json(200, {
    demo: demoOffered(env),
    apple: appleOffered(env),
    deleteAccount: true,
    ...legalUrls(url.origin),
  })
}

/** Step 2: check the request, keep it, and go to Google. */
async function start(
  request: Request,
  env: CloudflareEnv,
  url: URL,
): Promise<Response> {
  const challenge = url.searchParams.get('code_challenge')
  const method = url.searchParams.get('code_challenge_method')
  // A challenge comes with S256 (never `plain`), and S256 with a challenge.
  const target =
    method === (challenge === null ? null : 'S256')
      ? validTarget(url.searchParams.get('redirect'), challenge)
      : null
  const state = url.searchParams.get('state') ?? ''
  // A bad request never redirects anywhere: it can't be trusted to.
  if (!target || !STATE.test(state)) {
    return page(
      400,
      'This sign-in link isn’t valid. Start again from the Sportsline app.',
    )
  }
  const pending: Pending = {
    id: crypto.randomUUID(),
    ...target,
    state,
    name: deviceName(url.searchParams.get('name')),
    at: Date.now(),
  }

  const auth = getAuth(env, url.origin)
  const { headers, response } = await auth.api.signInSocial({
    body: {
      provider: 'google',
      callbackURL: COMPLETE_PATH,
      errorCallbackURL: COMPLETE_PATH,
      disableRedirect: true,
    },
    headers: request.headers,
    returnHeaders: true,
  })
  if (!response.url) throw new Error('Google sign-in gave no URL')
  // Google's account chooser every time, so the Viewer sees which account
  // the app signs in as (the web app's own sign-in is unchanged).
  const google = new URL(response.url)
  google.searchParams.set('prompt', 'select_account')

  const out = new Headers({ location: google.href, 'cache-control': 'no-store' })
  // Better Auth's OAuth state cookie, and ours.
  for (const cookie of headers.getSetCookie()) out.append('set-cookie', cookie)
  out.append(
    'set-cookie',
    cookieHeader(url, await seal(env, pending), PENDING_MS / 1000),
  )
  return new Response(null, { status: 302, headers: out })
}

/** Step 3: signed in; hand the app its device token, or a phone its code. */
async function complete(
  request: Request,
  env: CloudflareEnv,
  url: URL,
): Promise<Response> {
  const pending = await unseal(env, readCookie(request, COOKIE))
  const clear = cookieHeader(url, '', 0)
  if (!pending || Date.now() - pending.at > PENDING_MS) {
    return page(
      400,
      'This sign-in has expired. Start again from the Sportsline app.',
      { 'set-cookie': clear },
    )
  }
  const back = (params: Record<string, string>) => {
    const to = new URL(pending.redirect)
    for (const [k, v] of Object.entries({ ...params, state: pending.state }))
      to.searchParams.set(k, v)
    // Google's redirect can end in `#`, and WebKit carries a fragment through
    // redirects that have none, so a phone's app can be handed this address
    // with `#` on its end. Something the app ignores goes last, to take it: on
    // `state` it would fail the app's check. (A Mac's listener is never sent
    // a fragment.)
    if (pending.challenge !== undefined) to.searchParams.set('end', '1')
    return new Response(null, {
      status: 302,
      headers: {
        location: to.href,
        'set-cookie': clear,
        'cache-control': 'no-store',
      },
    })
  }

  // Better Auth sends a failed or cancelled Google sign-in here as ?error=.
  // One refusal is worth telling apart: they aren't on the sign-up list.
  const failed = url.searchParams.get('error')
  if (failed !== null)
    return back({
      error: failed === NOT_INVITED ? NOT_INVITED : 'access_denied',
    })

  const session = await getAuth(env, url.origin).api.getSession({
    headers: request.headers,
  })
  // Only a session this sign-in made: an older one in the same browser
  // (the web app's) never stands in for choosing an account just now.
  const madeAt = session ? new Date(session.session.createdAt).getTime() : NaN
  if (!session?.user || !(madeAt >= pending.at - 1_000)) {
    return back({ error: 'access_denied' })
  }

  const db = dbFromD1(env.DB)
  // The pending id is the token's id: a second complete of the same
  // request fails here, on the primary key.
  const exists = await db
    .select({ id: apiTokens.id })
    .from(apiTokens)
    .where(eq(apiTokens.id, pending.id))
    .get()
  const used = () =>
    page(
      400,
      'This sign-in was already used. Start again from the Sportsline app.',
      { 'set-cookie': clear },
    )
  if (exists) return used()
  if (pending.challenge !== undefined) {
    const code = await issueCode(
      db,
      session.user.id,
      { ...pending, challenge: pending.challenge },
    )
    return code ? back({ code }) : used()
  }
  const { token } = await createToken(
    db,
    session.user.id,
    pending.name,
    ['read'],
    new Date(),
    'device',
    pending.id,
  )
  await retireOldDevices(env, session.user.id, pending.id)
  return back({ token })
}

/**
 * A phone's one-use code, or null if this sign-in already had one. The row's
 * id is the request's, so of two completes at once only one gets a code. It's
 * kept, spent or not, for as long as the request could complete again; Better
 * Auth clears expired rows each time it reads the table.
 */
async function issueCode(
  db: Database,
  viewerId: string,
  pending: Pending & { challenge: string },
): Promise<string | null> {
  const code = base64url(crypto.getRandomValues(new Uint8Array(32)))
  const goodUntil = Date.now() + CODE_MS
  const value: IssuedCode = {
    viewerId,
    challenge: pending.challenge,
    stateHash: await hashToken(pending.state),
    name: pending.name,
    goodUntil,
  }
  const issued = await db
    .insert(verification)
    .values({
      id: pending.id,
      identifier: await codeKey(code),
      value: JSON.stringify(value),
      expiresAt: new Date(Math.max(goodUntil, pending.at + PENDING_MS)),
    })
    .onConflictDoNothing()
    .returning({ id: verification.id })
  return issued.length > 0 ? code : null
}

/** The largest redemption taken: a code, a verifier and a state. */
const MAX_REDEEM_BYTES = 2_048

/** A POST's JSON as text, or the refusal it gets instead. */
export async function jsonText(
  request: Request,
  most: number,
): Promise<string | Response> {
  if (request.method !== 'POST')
    return refusal(405, 'method_not_allowed', 'Only POST is served', {
      allow: 'POST',
    })
  const type = request.headers.get('content-type')?.split(';')[0]?.trim()
  if (type?.toLowerCase() !== 'application/json')
    return refusal(415, 'bad_request', 'Send application/json')
  const tooLarge = () => refusal(413, 'bad_request', 'Request body too large')
  if (Number(request.headers.get('content-length')) > most) return tooLarge()
  const bytes = await request.arrayBuffer()
  return bytes.byteLength > most ? tooLarge() : new TextDecoder().decode(bytes)
}

/**
 * `POST /native/connect/token`: the iPhone app trades its code for a device
 * token, the only place that token is ever sent. Cookies are ignored, and
 * without CORS headers no other site's page can call it.
 */
async function redeem(request: Request, env: CloudflareEnv): Promise<Response> {
  try {
    const text = await jsonText(request, MAX_REDEEM_BYTES)
    if (typeof text !== 'string') return text
    const sent = redemption(text)
    // Not a code of ours, whatever else it is: no need to look it up.
    if (!BYTES_32.test(sent.code)) return invalidCode()
    if (!(await allowed(request, env)))
      return refusal(
        429,
        'rate_limited',
        'Too many sign-ins from here. Try again in a minute.',
        { 'retry-after': '60' },
      )
    const token = await tokenFor(env, sent)
    return token ? json(200, { token }) : invalidCode()
  } catch (error) {
    await reportError(env, 'native-connect', error, { path: TOKEN_PATH })
    return refusal(500, 'internal', 'Something went wrong. Start again.')
  }
}

interface Redemption {
  code: string
  verifier: string
  state: string
}

/** The body's three strings; anything missing or odd is ''. */
function redemption(text: string): Redemption {
  let body: unknown = null
  try {
    body = JSON.parse(text)
  } catch {
    // Not JSON: no code in it.
  }
  const field = (name: string) => {
    const value = (body as Record<string, unknown> | null)?.[name]
    return typeof value === 'string' ? value : ''
  }
  return {
    code: field('code'),
    verifier: field('code_verifier'),
    state: field('state'),
  }
}

/** Spend the code and, if all of it matches, mint the phone's token. */
async function tokenFor(
  env: CloudflareEnv,
  sent: Redemption,
): Promise<string | null> {
  const db = dbFromD1(env.DB)
  // One statement both finds the code and spends it, so of any number of
  // requests at once a single one goes on. Spent before it's checked: a
  // stolen code gets one guess, not many.
  const row = await db
    .update(verification)
    .set({ identifier: sql`'native-spent:' || ${verification.id}` })
    .where(eq(verification.identifier, await codeKey(sent.code)))
    .returning({ id: verification.id, value: verification.value })
    .get()
  if (!row) return null
  const issued = JSON.parse(row.value) as IssuedCode
  const challenge = base64url(
    new Uint8Array(
      await crypto.subtle.digest('SHA-256', encoder.encode(sent.verifier)),
    ),
  )
  const matches =
    VERIFIER.test(sent.verifier) &&
    sameText(challenge, issued.challenge) &&
    sameText(await hashToken(sent.state), issued.stateHash)
  if (!matches || Date.now() >= issued.goodUntil) return null
  const viewer = await db
    .select({ id: user.id })
    .from(user)
    .where(eq(user.id, issued.viewerId))
    .get()
  if (!viewer) return null
  const { token } = await createToken(
    db,
    viewer.id,
    issued.name,
    ['read'],
    new Date(),
    'device',
    row.id,
  )
  await retireOldDevices(env, viewer.id, row.id)
  return token
}

/** Compare two texts of ours in a time that doesn't say where they differ. */
function sameText(a: string, b: string): boolean {
  if (a.length !== b.length) return false
  let diff = 0
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i)
  return diff === 0
}

/**
 * Redemptions per address (wrangler.jsonc, SIGN_IN_LIMIT). A code can't be
 * guessed; this keeps anyone from making D1 look for them all day. A limiter
 * that's missing or down lets the sign-in through.
 */
export async function allowed(request: Request, env: CloudflareEnv): Promise<boolean> {
  if (!env.SIGN_IN_LIMIT) return true
  try {
    const key = request.headers.get('cf-connecting-ip') ?? 'unknown'
    return (await env.SIGN_IN_LIMIT.limit({ key })).success
  } catch (error) {
    await reportError(env, 'native-connect', error, { step: 'rate-limit' })
    return true
  }
}

export function json(
  status: number,
  body: unknown,
  headers: Record<string, string> = {},
): Response {
  return Response.json(body, {
    status,
    headers: { 'cache-control': 'no-store', ...headers },
  })
}

/** An error in /api/v1's shape. */
export function refusal(
  status: number,
  code: string,
  message: string,
  headers?: Record<string, string>,
): Response {
  return json(status, { error: { code, message } }, headers)
}

/** One answer for every code that doesn't work, so it can't say why. */
const invalidCode = () =>
  refusal(400, 'invalid_code', 'This sign-in has expired. Start again.')

/**
 * Past MAX_DEVICES, sign out the Viewer's least recently used devices,
 * never the one just signed in (`keepId`).
 */
export async function retireOldDevices(
  env: CloudflareEnv,
  viewerId: string,
  keepId: string,
): Promise<void> {
  const db = dbFromD1(env.DB)
  const active = await db
    .select({ id: apiTokens.id })
    .from(apiTokens)
    .where(
      and(
        eq(apiTokens.viewerId, viewerId),
        eq(apiTokens.kind, 'device'),
        isNull(apiTokens.revokedAt),
        ne(apiTokens.id, keepId),
      ),
    )
    // Least recently used first: last use, or when made if never used
    // (a bare last_used_at would put every never-used token, NULL, first).
    .orderBy(
      asc(sql`coalesce(${apiTokens.lastUsedAt}, ${apiTokens.createdAt})`),
      asc(apiTokens.createdAt),
    )
  // The new token counts toward the cap but is never a candidate.
  const extra = active.slice(0, Math.max(0, active.length + 1 - MAX_DEVICES))
  const at = new Date().toISOString()
  for (const { id } of extra) {
    await db.batch([
      db
        .update(apiTokens)
        .set({ revokedAt: at })
        .where(and(eq(apiTokens.id, id), eq(apiTokens.viewerId, viewerId))),
      forgetPhone(db, id),
      forgetCardPhone(db, id),
    ])
    await tellCard(env, viewerId, id)
    await hangUp(env, { tokenId: id })
  }
}

/** What the Agents page calls it: the app's name for the device, or "Mac". */
export function deviceName(value: string | null): string {
  // eslint-disable-next-line no-control-regex
  const name = (value ?? '').replace(/[\u0000-\u001f\u007f]/g, '').trim()
  return name.slice(0, 60) || DEFAULT_NAME
}

// ─── The signed cookie ──────────────────────────────────────────────────────

function cookieHeader(url: URL, value: string, maxAge: number): string {
  return [
    `${COOKIE}=${value}`,
    `Path=${CONNECT_PATH}`,
    `Max-Age=${maxAge}`,
    'HttpOnly',
    // Google's return is a top-level GET navigation: Lax still sends it.
    'SameSite=Lax',
    ...(url.protocol === 'https:' ? ['Secure'] : []),
  ].join('; ')
}

function readCookie(request: Request, name: string): string | null {
  for (const part of (request.headers.get('cookie') ?? '').split(';')) {
    const at = part.indexOf('=')
    if (at > 0 && part.slice(0, at).trim() === name)
      return part.slice(at + 1).trim()
  }
  return null
}

const encoder = new TextEncoder()

function base64url(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes))
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replaceAll('=', '')
}

function fromBase64url(text: string): Uint8Array<ArrayBuffer> {
  const b64 = text.replaceAll('-', '+').replaceAll('_', '/')
  return Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))
}

function hmacKey(env: CloudflareEnv): Promise<CryptoKey> {
  return crypto.subtle.importKey(
    'raw',
    encoder.encode(`native-connect:${env.BETTER_AUTH_SECRET}`),
    { name: 'HMAC', hash: 'SHA-256' },
    false,
    ['sign', 'verify'],
  )
}

/** `payload.signature`, both base64url: readable, but not forgeable. */
async function seal(env: CloudflareEnv, pending: Pending): Promise<string> {
  const body = encoder.encode(JSON.stringify(pending))
  const signature = await crypto.subtle.sign('HMAC', await hmacKey(env), body)
  return `${base64url(body)}.${base64url(new Uint8Array(signature))}`
}

async function unseal(
  env: CloudflareEnv,
  value: string | null,
): Promise<Pending | null> {
  const [body, signature, extra] = value?.split('.') ?? []
  if (!body || !signature || extra !== undefined) return null
  try {
    const bytes = fromBase64url(body)
    const ok = await crypto.subtle.verify(
      'HMAC',
      await hmacKey(env),
      fromBase64url(signature),
      bytes,
    )
    if (!ok) return null
    const pending = JSON.parse(new TextDecoder().decode(bytes)) as Pending
    // Signed by us, but checked again as if it weren't.
    return validTarget(pending.redirect, pending.challenge ?? null) &&
      STATE.test(pending.state) &&
      typeof pending.id === 'string' &&
      typeof pending.at === 'number'
      ? pending
      : null
  } catch {
    return null
  }
}

// ─── The only page: when something's wrong, or done ──────────────────────────────────

function escapeHtml(text: string): string {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
}

/** A small page in Signal's colors, saying what went wrong. */
function page(
  status: number,
  message: string,
  headers: Record<string, string> = {},
): Response {
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<title>Sportsline</title>
<style>
:root{--bg:#e9e8e3;--surface:#f5f4ef;--fg:#121212;--muted:#64635d;--signal:#ff4f00}
@media (prefers-color-scheme:dark){:root{--bg:#111;--surface:#1a1a1a;--fg:#ededed;--muted:#8a8a84}}
body{margin:0;min-height:100vh;display:grid;place-items:center;background:var(--bg);color:var(--fg);font:15px/1.5 Inter,system-ui,sans-serif}
main{max-width:22rem;margin:1rem;padding:1.5rem;border-radius:14px;background:var(--surface);box-shadow:inset 0 1px 0 rgb(255 255 255 / .08)}
h1{margin:0 0 .5rem;font-size:1.05rem;display:flex;align-items:center;gap:.5rem}
h1 i{width:.5rem;height:.5rem;border-radius:50%;background:var(--signal)}
p{margin:0;color:var(--muted)}
</style></head>
<body><main><h1><i></i>Sportsline</h1><p>${escapeHtml(message)}</p></main></body></html>`
  return new Response(html, {
    status,
    headers: {
      'content-type': 'text/html; charset=utf-8',
      'cache-control': 'no-store',
      ...headers,
    },
  })
}
