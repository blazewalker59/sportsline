/**
 * Sign in with Apple's other half (docs/adr/0026): which apps it's for, and
 * telling Apple when someone's account is deleted. That needs a key only
 * the owner can make; without it signing in works, and Apple isn't told.
 * Server only.
 */

import { SignJWT, importPKCS8 } from 'jose'
import { and, eq } from 'drizzle-orm'
import type { CloudflareEnv, Database } from '@/lib/db'
import { account } from '@/lib/db/schema'
import { seal, unseal } from '@/lib/kalshi/vault'
import { withDeadline } from '@/lib/sources/pool'

type AppsEnv = Pick<CloudflareEnv, 'IOS_APP_IDS' | 'APPLE_SIGN_IN'>
type KeyEnv = Pick<
  CloudflareEnv,
  | 'IOS_APP_IDS'
  | 'APPLE_SIGN_IN_KEY_ID'
  | 'APPLE_SIGN_IN_PRIVATE_KEY'
  | 'KALSHI_ENCRYPTION_KEY'
>

const APPLE = 'https://appleid.apple.com'
const TIMEOUT_MS = 8_000

const appId = (env: AppsEnv) =>
  /^([A-Z0-9]{10})\.([A-Za-z0-9.-]+)$/.exec(
    (env.IOS_APP_IDS ?? '').split(',')[0].trim(),
  )

/** The iPhone app's bundle id, and its development build's. */
export function appleAudience(env: AppsEnv): Array<string> {
  const app = appId(env)
  return app ? [app[2], `${app[2]}.dev`] : []
}

export const appleOffered = (env: AppsEnv): boolean =>
  env.APPLE_SIGN_IN === 'on' && appleAudience(env).length > 0

/** Apple's client secret: a token signed with our key, good for minutes. */
async function clientSecret(
  env: KeyEnv,
  bundleId: string,
): Promise<string | null> {
  const team = appId(env)?.[1]
  if (!team || !env.APPLE_SIGN_IN_KEY_ID || !env.APPLE_SIGN_IN_PRIVATE_KEY)
    return null
  const pem = env.APPLE_SIGN_IN_PRIVATE_KEY.replaceAll('\\n', '\n')
  return new SignJWT({})
    .setProtectedHeader({ alg: 'ES256', kid: env.APPLE_SIGN_IN_KEY_ID })
    .setIssuer(team)
    .setSubject(bundleId)
    .setAudience(APPLE)
    .setIssuedAt()
    .setExpirationTime('5m')
    .sign(await importPKCS8(pem, 'ES256'))
}

const post = (path: string, form: Record<string, string>) =>
  withDeadline(TIMEOUT_MS, async (signal) => {
    const res = await fetch(`${APPLE}${path}`, {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams(form).toString(),
      signal,
    })
    return { status: res.status, text: await res.text() }
  })

interface AppleAccess {
  bundleId: string
  refreshToken: string
}

const context = (viewerId: string) =>
  ({ purpose: 'apple-sign-in', viewerId }) as const

const theirs = (viewerId: string) =>
  and(eq(account.userId, viewerId), eq(account.providerId, 'apple'))

/**
 * Trade the app's one-use code for what revokes this sign-in later, kept
 * sealed to its Viewer. Best effort: it's no part of signing in.
 */
export async function keepAppleAccess(
  env: KeyEnv,
  db: Database,
  viewerId: string,
  { bundleId, code }: { bundleId: string; code: string },
): Promise<void> {
  const secret = await clientSecret(env, bundleId)
  if (!secret || !code) return
  const { status, text } = await post('/auth/token', {
    client_id: bundleId,
    client_secret: secret,
    code,
    grant_type: 'authorization_code',
  })
  if (status !== 200) throw new Error(`Apple ${status} for the sign-in code`)
  const { refresh_token: refreshToken } = JSON.parse(text) as {
    refresh_token?: string
  }
  if (!refreshToken) return
  const access: AppleAccess = { bundleId, refreshToken }
  const sealed = await seal(
    env.KALSHI_ENCRYPTION_KEY,
    JSON.stringify(access),
    context(viewerId),
  )
  await db
    .update(account)
    .set({ refreshToken: JSON.stringify(sealed) })
    .where(theirs(viewerId))
}

/** What was kept to revoke it with, still sealed; read before deleting. */
export async function appleAccess(
  db: Database,
  viewerId: string,
): Promise<string | null> {
  const row = await db
    .select({ sealed: account.refreshToken })
    .from(account)
    .where(theirs(viewerId))
    .get()
  return row?.sealed ?? null
}

/** Take Sportsline off their Apple Account, as Apple asks of a deletion. */
export async function revokeApple(
  env: KeyEnv,
  viewerId: string,
  sealed: string,
): Promise<void> {
  const { bundleId, refreshToken } = JSON.parse(
    await unseal(
      env.KALSHI_ENCRYPTION_KEY,
      JSON.parse(sealed) as { ciphertext: string; iv: string },
      context(viewerId),
    ),
  ) as AppleAccess
  const secret = await clientSecret(env, bundleId)
  if (!secret) return
  const { status } = await post('/auth/revoke', {
    client_id: bundleId,
    client_secret: secret,
    token: refreshToken,
    token_type_hint: 'refresh_token',
  })
  if (status !== 200) throw new Error(`Apple ${status} for a revocation`)
}
