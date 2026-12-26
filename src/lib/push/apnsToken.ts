/**
 * The provider token (an ES256 JWT) APNs requests carry. Apple refuses one
 * over an hour old, and refuses new ones made more than once every 20
 * minutes. So one place signs them, the Scheduler (there's exactly one),
 * every 45 minutes at most and only when a notification needs it; each
 * isolate that sends keeps a copy until it's 50 minutes old. Server only.
 */

import { b64urlEncode } from './webpush'
import type { ApnsConfig, ApnsEnvironment, ApnsKey } from './apns'
import type { CloudflareEnv } from '@/lib/db'

const MINUTE = 60_000
/** Sign a new one when the last is this old (20–60 minutes, Apple says). */
export const RESIGN_AFTER_MS = 45 * MINUTE
/** An isolate asks again when its copy is this old. */
export const REUSE_FOR_MS = 50 * MINUTE

export interface ProviderToken {
  keyId: string
  token: string
  issuedAt: number
}

export async function signProviderToken(
  key: ApnsKey,
  teamId: string,
  now: number,
): Promise<ProviderToken> {
  const part = (value: unknown) =>
    b64urlEncode(new TextEncoder().encode(JSON.stringify(value)))
  const unsigned = `${part({ alg: 'ES256', kid: key.id })}.${part({
    iss: teamId,
    iat: Math.floor(now / 1000),
  })}`
  const signature = await crypto.subtle.sign(
    { name: 'ECDSA', hash: 'SHA-256' },
    await importKey(key.privateKey),
    new TextEncoder().encode(unsigned),
  )
  return {
    keyId: key.id,
    token: `${unsigned}.${b64urlEncode(new Uint8Array(signature))}`,
    issuedAt: now,
  }
}

/** Import a .p8 file's text. Its error never quotes the key. */
async function importKey(p8: string): Promise<CryptoKey> {
  try {
    const der = atob(p8.replace(/-----[^-]+-----|\\n|\s/g, ''))
    return await crypto.subtle.importKey(
      'pkcs8',
      Uint8Array.from(der, (c) => c.charCodeAt(0)),
      { name: 'ECDSA', namedCurve: 'P-256' },
      false,
      ['sign'],
    )
  } catch {
    throw new Error('The APNs key is not the text of a .p8 file')
  }
}

/** What the Scheduler keeps the last token in (its Durable Object storage). */
export interface TokenStore {
  get: (key: string) => Promise<ProviderToken | undefined>
  put: (key: string, value: ProviderToken) => Promise<void>
}

/** The Scheduler's side: the last token, or a new one once it's old. */
export async function currentProviderToken(
  store: TokenStore,
  config: ApnsConfig,
  environment: ApnsEnvironment,
  now = Date.now(),
): Promise<ProviderToken | null> {
  const key = config.keys[environment]
  if (!key) return null
  const at = `apnsToken:${environment}`
  const last = await store.get(at)
  if (last?.keyId === key.id && now - last.issuedAt < RESIGN_AFTER_MS)
    return last
  const signed = await signProviderToken(key, config.teamId, now)
  await store.put(at, signed)
  return signed
}

/** This isolate's copies, by Key ID and environment. */
const copies = new Map<string, ProviderToken>()

/** The sending side: this isolate's copy, or the Scheduler's token. */
export function providerTokens(
  env: Pick<CloudflareEnv, 'SCHEDULER'>,
  config: ApnsConfig,
): (environment: ApnsEnvironment) => Promise<string> {
  return async (environment) => {
    const at = `${environment}:${config.keys[environment]?.id}`
    const copy = copies.get(at)
    if (copy && Date.now() - copy.issuedAt < REUSE_FOR_MS) return copy.token
    const fresh = await env.SCHEDULER.get(
      env.SCHEDULER.idFromName('global'),
    ).apnsToken(environment)
    if (!fresh) throw new Error('No APNs key for this environment')
    copies.set(at, fresh)
    return fresh.token
  }
}
