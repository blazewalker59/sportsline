/**
 * `POST /native/connect/apple`: the iPhone app's Sign in with Apple
 * (docs/adr/0026). iOS gives the app an identity token; Better Auth checks
 * Apple signed it for our app and that its nonce is this app's own, then
 * finds or makes the account as it does for Google, the sign-up list
 * (0023) included. The app gets a device token, as from
 * `/native/connect/token`. Server only.
 */

import { APIError } from 'better-auth/api'
import { and, eq } from 'drizzle-orm'
import { decodeJwt } from 'jose'
import { z } from 'zod'
import { appleAudience, appleOffered, keepAppleAccess } from './appleApps'
import {
  allowed,
  deviceName,
  json,
  jsonText,
  refusal,
  retireOldDevices,
} from './connect'
import type { CloudflareEnv } from '@/lib/db'
import { createToken, hashToken } from '@/lib/agents/tokens'
import { getAuth } from '@/lib/auth/server'
import { NOT_INVITED } from '@/lib/auth/signUpList'
import { dbFromD1 } from '@/lib/db'
import { account, session, user, verification } from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'

const MAX_BYTES = 12_288
/** Apple's token is good for a day; ours to use for this long. */
const FRESH_MS = 10 * 60_000

const appleInput = z.object({
  identityToken: z.string().min(1).max(6_000),
  authorizationCode: z.string().max(2_000).default(''),
  nonce: z.string().regex(/^[\w-]{43,128}$/),
  firstName: z.string().max(100).default(''),
  lastName: z.string().max(100).default(''),
  name: z.string().max(200).default('iPhone'),
})

const invalid = () =>
  refusal(400, 'invalid_sign_in', 'That sign-in didn’t finish. Try again.')

export async function signInWithApple(
  request: Request,
  env: CloudflareEnv,
): Promise<Response> {
  if (!appleOffered(env)) return refusal(404, 'not_found', 'Not offered here')
  try {
    const text = await jsonText(request, MAX_BYTES)
    if (typeof text !== 'string') return text
    let body: unknown = null
    try {
      body = JSON.parse(text)
    } catch {
      // Not JSON: refused below.
    }
    const input = appleInput.safeParse(body)
    if (!input.success) return invalid()
    if (!(await allowed(request, env)))
      return refusal(
        429,
        'rate_limited',
        'Too many sign-ins from here. Try again in a minute.',
        { 'retry-after': '60' },
      )
    return await signIn(env, new URL(request.url).origin, input.data)
  } catch (error) {
    await reportError(env, 'native-connect', error, { step: 'apple' })
    return refusal(500, 'internal', 'Something went wrong. Try again.')
  }
}

/** What a token says, before anyone has checked it's Apple's. */
function claimsOf(token: string) {
  try {
    const { iat, sub, aud, email } = decodeJwt<{ email?: unknown }>(token)
    if (!iat || !sub || typeof aud !== 'string') return null
    return { iat, sub, aud, email: typeof email === 'string' ? email : '' }
  } catch {
    return null
  }
}

async function signIn(
  env: CloudflareEnv,
  origin: string,
  input: z.output<typeof appleInput>,
): Promise<Response> {
  const db = dbFromD1(env.DB)
  const now = Date.now()
  const claims = claimsOf(input.identityToken)
  if (!claims || now - claims.iat * 1000 > FRESH_MS) return invalid()

  const knownEmail = async (appleId: string) =>
    (
      await db
        .select({ email: user.email })
        .from(account)
        .innerJoin(user, eq(user.id, account.userId))
        .where(
          and(eq(account.providerId, 'apple'), eq(account.accountId, appleId)),
        )
        .get()
    )?.email ?? null

  const auth = getAuth(env, origin, {
    audience: appleAudience(env),
    knownEmail,
  })
  let signedIn
  try {
    signedIn = await auth.api.signInSocial({
      body: {
        provider: 'apple',
        idToken: {
          token: input.identityToken,
          nonce: input.nonce,
          user: {
            name: { firstName: input.firstName, lastName: input.lastName },
          },
        },
      },
    })
  } catch (error) {
    if (!(error instanceof APIError)) throw error
    if (error.message.includes(NOT_INVITED) || error.body?.code === NOT_INVITED)
      return json(403, {
        error: {
          code: NOT_INVITED,
          message:
            'You’re not on the list yet. Ask whoever invited you to add this address, then try again.',
          // From a token Apple signed: the sign-up list is asked after that.
          email: claims.email,
        },
      })
    // Ours, not theirs: Apple's keys unread, or the database.
    if (error.statusCode >= 500) throw error
    return invalid()
  }
  if (!('user' in signedIn)) throw new Error('Apple sign-in gave no user')
  const viewerId = signedIn.user.id
  // It's an app's sign-in: the browser session that came with it isn't used.
  await db.delete(session).where(eq(session.token, signedIn.token))

  // Each of Apple's tokens signs in once. Counted after it's checked, so
  // nothing anyone makes up is ever kept.
  const used = `apple-used:${await hashToken(input.identityToken)}`
  const first = await db
    .insert(verification)
    .values({
      id: used,
      identifier: used,
      value: '',
      expiresAt: new Date(claims.iat * 1000 + FRESH_MS + 60_000),
    })
    .onConflictDoNothing()
    .returning({ id: verification.id })
  if (first.length === 0) return invalid()

  await keepAppleAccess(env, db, viewerId, {
    bundleId: claims.aud,
    code: input.authorizationCode,
  }).catch((error: unknown) =>
    reportError(env, 'native-connect', error, { step: 'apple-access' }),
  )
  const { id, token } = await createToken(
    db,
    viewerId,
    deviceName(input.name),
    ['read'],
    new Date(),
    'device',
  )
  await retireOldDevices(env, viewerId, id)
  return json(200, { token })
}
