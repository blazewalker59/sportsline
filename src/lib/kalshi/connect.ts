/**
 * Connecting a Viewer's Kalshi, shared by the web's server functions and
 * `/api/v1` (docs/adr/0003, 0022). Each way ends the same: Kalshi has said
 * the access only reads, and what gives it is sealed to its Viewer.
 *
 * - `connectWithKey`: a read-only key they made and pasted (the web).
 * - `startKey`, `finishKey`: a key pair we make. They give Kalshi its public
 *   half and bring back the key's ID, so no private key is ever handled.
 * - `startSignIn`, `finishSignIn`: Kalshi's own sign-in page (./oauth).
 *
 * What's begun waits in Better Auth's `verification` table (as the phone's
 * sign-in codes do), sealed to its Viewer; it deletes what has expired.
 * Server only.
 */

import { and, eq, gt } from 'drizzle-orm'
import { z } from 'zod'
import { KalshiError, apiKeys } from './client'
import { importSigningKey } from './keys'
import {
  KALSHI_ISSUER,
  KALSHI_SCOPE,
  authorizeUrl,
  openTokens,
  redeemCode,
  revokeTokens,
  sealTokens,
  secret,
  signInOffered,
} from './oauth'
import { signedInPortfolio } from './portfolio'
import { isReadOnly } from './scopes'
import { refreshPrices, syncAccount } from './sync'
import { seal, unseal } from './vault'
import type { KalshiConnection } from './read'
import type { SigningKey } from './keys'
import type { CloudflareEnv } from '@/lib/db'
import type { ViewerContext } from '@/lib/viewer/context'
import {
  cashOutQuotes,
  kalshiAccounts,
  kalshiTradeKeys,
  predictions,
  tradeProposals,
  verification,
} from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'
import { startViewerSync } from '@/lib/live/startViewerSync'
import { TryAgain, UserError } from '@/lib/userError'

type Ctx = Pick<ViewerContext, 'db' | 'env' | 'viewer'>

export const kalshiKeyIdInput = z.string().trim().min(8).max(100)

export const kalshiKeyFinishInput = z.object({ keyId: kalshiKeyIdInput })
export const kalshiSignInFinishInput = z.object({
  code: z.string().min(1).max(4_000),
  state: z.string().length(43),
  /** Who Kalshi's answer says it's from, when it says. */
  iss: z.string().max(300).optional(),
})

/** Store it, read their Predictions straight away, and keep them current. */
async function link(
  { db, env, viewer }: Ctx,
  value: Pick<
    typeof kalshiAccounts.$inferInsert,
    'keyId' | 'keyType' | 'keyCiphertext' | 'keyIv' | 'scopes'
  >,
): Promise<KalshiConnection> {
  const viewerId = viewer.id
  const was = await db
    .select()
    .from(kalshiAccounts)
    .where(eq(kalshiAccounts.viewerId, viewerId))
    .get()
  const row = {
    viewerId,
    ...value,
    status: 'ok' as const,
    lastError: null,
    connectedAt: new Date().toISOString(),
    syncedAt: null,
    changeDisplay: was?.changeDisplay ?? ('dollars' as const),
  }
  await db
    .insert(kalshiAccounts)
    .values(row)
    .onConflictDoUpdate({ target: kalshiAccounts.viewerId, set: row })
  if (was) await endSignIn(env, viewerId, was)
  try {
    await syncAccount(env, viewerId)
    await refreshPrices(env, viewerId)
  } catch (error) {
    await reportError(env, 'kalshi', error, { viewerId, step: 'connect' })
  }
  await startViewerSync(env, viewerId)
  return {
    keyId: row.keyId,
    status: 'ok',
    lastError: null,
    syncedAt: new Date().toISOString(),
    changeDisplay: row.changeDisplay,
  }
}

/** A sign-in we no longer use is ended at Kalshi too. */
export async function endSignIn(
  env: CloudflareEnv,
  viewerId: string,
  row: Parameters<typeof openTokens>[2],
): Promise<void> {
  if (row.keyType !== 'sign-in') return
  const tokens = await openTokens(env, viewerId, row).catch(() => null)
  if (tokens) await revokeTokens(env, tokens)
}

/** Kalshi must take this key, and say it only reads. Returns its scopes. */
async function readOnlyScopes(
  keyId: string,
  signer: SigningKey,
  refused: string,
): Promise<Array<string>> {
  let keys
  try {
    keys = await apiKeys({ keyId, signer })
  } catch (error) {
    if (
      error instanceof KalshiError &&
      (error.status === 401 || error.status === 403)
    )
      throw new UserError(refused)
    throw new TryAgain('Couldn’t reach Kalshi to check the key. Try again.')
  }
  const key = keys.find((k) => k.api_key_id === keyId)
  if (!isReadOnly(key?.scopes)) {
    throw new UserError(
      'This key can trade. Sportsline only accepts read-only keys: create one with only the Read scope in Kalshi.',
    )
  }
  return key!.scopes!
}

/** With a read-only key they made (docs/adr/0003). */
export async function connectWithKey(
  ctx: Ctx,
  data: { keyId: string; privateKey: string },
): Promise<KalshiConnection> {
  let signer
  try {
    signer = await importSigningKey(data.privateKey)
  } catch {
    throw new UserError(
      'That isn’t a private key Kalshi issues. Paste the whole key, including its BEGIN and END lines.',
    )
  }
  const scopes = await readOnlyScopes(
    data.keyId,
    signer,
    'Kalshi didn’t accept this key. Check the key ID matches the private key.',
  )
  return keep(ctx, data.keyId, signer, data.privateKey, scopes)
}

async function keep(
  ctx: Ctx,
  keyId: string,
  signer: SigningKey,
  privateKey: string,
  scopes: Array<string>,
): Promise<KalshiConnection> {
  const sealed = await seal(ctx.env.KALSHI_ENCRYPTION_KEY, privateKey, {
    purpose: 'kalshi-read',
    viewerId: ctx.viewer.id,
  })
  return link(ctx, {
    keyId,
    keyType: signer.type,
    keyCiphertext: sealed.ciphertext,
    keyIv: sealed.iv,
    scopes,
  })
}

// ─── What's been begun ─────────────────────────────────────────────────────

/** Time to find the page on Kalshi, or to go and find a password. */
const KEY_MS = 24 * 3_600_000
const SIGN_IN_MS = 15 * 60_000

type Begun = 'kalshi-key' | 'kalshi-sign-in'
/** One of each at a time, per Viewer. */
const begunId = (what: Begun, viewerId: string) => `${what}:${viewerId}`

const waiting = (viewerId: string) =>
  ({ purpose: 'kalshi-connecting', viewerId }) as const

async function begin(
  { db, env, viewer }: Ctx,
  what: Begun,
  value: unknown,
  ms: number,
): Promise<void> {
  const identifier = begunId(what, viewer.id)
  const sealed = await seal(
    env.KALSHI_ENCRYPTION_KEY,
    JSON.stringify(value),
    waiting(viewer.id),
  )
  await db.batch([
    db.delete(verification).where(eq(verification.identifier, identifier)),
    db.insert(verification).values({
      id: crypto.randomUUID(),
      identifier,
      value: JSON.stringify(sealed),
      expiresAt: new Date(Date.now() + ms),
    }),
  ])
}

async function openBegun<T>(
  { env, viewer }: Ctx,
  row: { value: string } | undefined,
): Promise<T | null> {
  if (!row) return null
  return JSON.parse(
    await unseal(
      env.KALSHI_ENCRYPTION_KEY,
      JSON.parse(row.value) as { ciphertext: string; iv: string },
      waiting(viewer.id),
    ),
  ) as T
}

const current = (what: Begun, viewerId: string) =>
  and(
    eq(verification.identifier, begunId(what, viewerId)),
    gt(verification.expiresAt, new Date()),
  )

// ─── A key pair of ours ────────────────────────────────────────────────────

interface KeyPair {
  publicKey: string
  privateKey: string
}

function pem(kind: 'PUBLIC' | 'PRIVATE', der: ArrayBuffer): string {
  let bin = ''
  for (const b of new Uint8Array(der)) bin += String.fromCharCode(b)
  const lines = btoa(bin).match(/.{1,64}/g) ?? []
  return [`-----BEGIN ${kind} KEY-----`, ...lines, `-----END ${kind} KEY-----`]
    .join('\n')
    .concat('\n')
}

async function makePair(): Promise<KeyPair> {
  const pair = (await crypto.subtle.generateKey({ name: 'Ed25519' }, true, [
    'sign',
    'verify',
  ])) as CryptoKeyPair
  const [publicDer, privateDer] = (await Promise.all([
    crypto.subtle.exportKey('spki', pair.publicKey),
    crypto.subtle.exportKey('pkcs8', pair.privateKey),
  ])) as [ArrayBuffer, ArrayBuffer]
  return {
    publicKey: pem('PUBLIC', publicDer),
    privateKey: pem('PRIVATE', privateDer),
  }
}

/**
 * The public key to give Kalshi. The same one for a day, so leaving and
 * coming back doesn't leave a key on Kalshi that nothing here matches.
 */
export async function startKey(ctx: Ctx): Promise<{ publicKey: string }> {
  const row = await ctx.db
    .select({ value: verification.value })
    .from(verification)
    .where(current('kalshi-key', ctx.viewer.id))
    .get()
  const had = await openBegun<KeyPair>(ctx, row).catch(() => null)
  if (had) return { publicKey: had.publicKey }
  const pair = await makePair()
  await begin(ctx, 'kalshi-key', pair, KEY_MS)
  return { publicKey: pair.publicKey }
}

/** The ID Kalshi gave that key. A wrong one can be corrected and sent again. */
export async function finishKey(
  ctx: Ctx,
  { keyId }: z.output<typeof kalshiKeyFinishInput>,
): Promise<KalshiConnection> {
  const row = await ctx.db
    .select({ value: verification.value })
    .from(verification)
    .where(current('kalshi-key', ctx.viewer.id))
    .get()
  const pair = await openBegun<KeyPair>(ctx, row)
  if (!pair)
    throw new UserError('That took too long. Start again with a new key.', 410)
  const signer = await importSigningKey(pair.privateKey)
  const scopes = await readOnlyScopes(
    keyId,
    signer,
    'Kalshi doesn’t know that key ID yet. Check you copied all of it, and that the public key was pasted in.',
  )
  const linked = await keep(ctx, keyId, signer, pair.privateKey, scopes)
  await ctx.db
    .delete(verification)
    .where(eq(verification.identifier, begunId('kalshi-key', ctx.viewer.id)))
  return linked
}

// ─── Kalshi's sign-in ──────────────────────────────────────────────────────

interface SignIn {
  state: string
  verifier: string
}

const NO_SIGN_IN = 'Kalshi’s sign-in isn’t available. Connect with a key.'

export async function startSignIn(ctx: Ctx): Promise<{ url: string }> {
  if (!signInOffered(ctx.env)) throw new UserError(NO_SIGN_IN, 404)
  const begun: SignIn = { state: secret(), verifier: secret() }
  await begin(ctx, 'kalshi-sign-in', begun, SIGN_IN_MS)
  return { url: await authorizeUrl(ctx.env, begun) }
}

/**
 * Finish with what Kalshi sent back. Only the Viewer who began it can: it's
 * found and opened by who's asking, and its `state` has to match. So a link
 * someone else began can never put this Viewer's Kalshi on their account.
 */
export async function finishSignIn(
  ctx: Ctx,
  input: z.output<typeof kalshiSignInFinishInput>,
): Promise<KalshiConnection> {
  if (!signInOffered(ctx.env)) throw new UserError(NO_SIGN_IN, 404)
  // Taken as it's read: it works once, whatever happens next.
  const [row] = await ctx.db
    .delete(verification)
    .where(current('kalshi-sign-in', ctx.viewer.id))
    .returning({ value: verification.value })
  const begun = await openBegun<SignIn>(ctx, row)
  const again = 'That sign-in didn’t finish. Start again.'
  if (!begun || begun.state !== input.state) throw new UserError(again)
  if (input.iss !== undefined && input.iss !== KALSHI_ISSUER)
    throw new UserError(again)

  let tokens
  try {
    tokens = await redeemCode(ctx.env, {
      code: input.code,
      verifier: begun.verifier,
    })
  } catch (error) {
    await reportError(ctx.env, 'kalshi', error, {
      viewerId: ctx.viewer.id,
      step: 'sign-in',
    })
    throw new UserError(again)
  }
  // It has to read what they hold before it counts as connected.
  try {
    await signedInPortfolio(tokens.access).positions()
  } catch (error) {
    await reportError(ctx.env, 'kalshi', error, {
      viewerId: ctx.viewer.id,
      step: 'sign-in-read',
    })
    await revokeTokens(ctx.env, tokens)
    throw new UserError(
      'Kalshi signed you in, but wouldn’t show your positions. Connect with a key.',
      410,
    )
  }
  const sealed = await sealTokens(ctx.env, ctx.viewer.id, tokens)
  return link(ctx, {
    keyId: 'Kalshi sign-in',
    keyType: 'sign-in',
    keyCiphertext: sealed.ciphertext,
    keyIv: sealed.iv,
    scopes: [KALSHI_SCOPE],
  })
}

/**
 * Forget Kalshi: how it's read, every Prediction read with it, and the
 * separate key that can sell (docs/adr/0008), with whatever waits on it.
 */
export async function disconnectKalshiAs(ctx: Ctx): Promise<void> {
  const { db, env, viewer } = ctx
  const was = await db
    .select()
    .from(kalshiAccounts)
    .where(eq(kalshiAccounts.viewerId, viewer.id))
    .get()
  // In one batch: a failure halfway can't leave a key behind.
  await db.batch([
    db.delete(predictions).where(eq(predictions.viewerId, viewer.id)),
    db.delete(kalshiAccounts).where(eq(kalshiAccounts.viewerId, viewer.id)),
    db.delete(kalshiTradeKeys).where(eq(kalshiTradeKeys.viewerId, viewer.id)),
    db.delete(cashOutQuotes).where(eq(cashOutQuotes.viewerId, viewer.id)),
    db
      .update(tradeProposals)
      .set({ status: 'rejected', decidedAt: new Date().toISOString() })
      .where(
        and(
          eq(tradeProposals.viewerId, viewer.id),
          eq(tradeProposals.status, 'pending'),
        ),
      ),
    ...(['kalshi-key', 'kalshi-sign-in'] as const).map((what) =>
      db
        .delete(verification)
        .where(eq(verification.identifier, begunId(what, viewer.id))),
    ),
  ])
  if (was) await endSignIn(env, viewer.id, was)
}
