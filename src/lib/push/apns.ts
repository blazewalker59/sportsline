/**
 * Alerts to the iPhone app through Apple's push service (APNs), beside Web
 * Push (./webpush): the request, and what Apple's answers mean. APNs speaks
 * only HTTP/2, which a deployed Worker's fetch does and local workerd
 * doesn't. Off, cleanly, until a key is stored (apnsConfig). Server only.
 *
 * A phone is a row in `push_subscriptions` like a browser: its endpoint is
 * `apns:<environment>:<device token>` and it names the app's API token.
 */

import type { PushFailure, PushResult } from './webpush'
import type { CloudflareEnv } from '@/lib/db'
import { withDeadline } from '@/lib/sources/pool'

export const APNS_ENVIRONMENTS = ['production', 'sandbox'] as const
/** `production` for TestFlight and the App Store; `sandbox` from Xcode. */
export type ApnsEnvironment = (typeof APNS_ENVIRONMENTS)[number]

export const APNS_HOSTS: Record<ApnsEnvironment, string> = {
  production: 'api.push.apple.com',
  sandbox: 'api.sandbox.push.apple.com',
}

export interface ApnsKey {
  /** Apple's 10-character Key ID. */
  id: string
  /** The .p8 file's text. */
  privateKey: string
}

export interface ApnsConfig {
  teamId: string
  /** The app's bundle id. */
  topic: string
  keys: Partial<Record<ApnsEnvironment, ApnsKey>>
}

/**
 * How to reach the app that IOS_APP_IDS names first, with a key for each
 * environment that has one; null (no iPhone Alerts) without any.
 */
export function apnsConfig(env: CloudflareEnv): ApnsConfig | null {
  const app = /^([A-Z0-9]{10})\.([A-Za-z0-9.-]+)$/.exec(
    (env.IOS_APP_IDS ?? '').split(',')[0].trim(),
  )
  if (!app) return null
  const key = (id?: string, privateKey?: string): ApnsKey | undefined =>
    id?.trim() && privateKey?.trim() ? { id: id.trim(), privateKey } : undefined
  const production = key(env.APNS_KEY_ID, env.APNS_PRIVATE_KEY)
  const sandbox = key(env.APNS_SANDBOX_KEY_ID, env.APNS_SANDBOX_PRIVATE_KEY)
  if (!production && !sandbox) return null
  return {
    teamId: app[1],
    topic: app[2],
    keys: { ...(production && { production }), ...(sandbox && { sandbox }) },
  }
}

const ENDPOINT = /^apns:(production|sandbox):([0-9a-f]+)$/

export function phoneEndpoint(
  environment: ApnsEnvironment,
  token: string,
): string {
  return `apns:${environment}:${token.toLowerCase()}`
}

/** An endpoint's phone, or null for a browser's. */
export function phoneOf(
  endpoint: string,
): { environment: ApnsEnvironment; token: string } | null {
  const m = ENDPOINT.exec(endpoint)
  return m ? { environment: m[1] as ApnsEnvironment, token: m[2] } : null
}

/** What an Alert says and opens, whatever carries it. */
export interface PushMessage {
  title: string
  body: string
  url: string
  /** The same tag: a newer Alert replaces the older one. */
  tag: string
  /** Puts right what an earlier one said: no sound, and no lit screen. */
  quiet?: boolean
}

/** Characters kept, so the payload stays under APNs' 4,096 bytes. */
const MAX_TITLE = 150
const MAX_BODY = 600

function cut(text: string, max: number): string {
  const chars = [...text]
  return chars.length > max ? `${chars.slice(0, max - 1).join('')}…` : text
}

export function apnsPayload(message: PushMessage): string {
  return JSON.stringify({
    aps: {
      alert: {
        title: cut(message.title, MAX_TITLE),
        body: cut(message.body, MAX_BODY),
      },
      ...(message.quiet
        ? { 'interruption-level': 'passive' }
        : { sound: 'default' }),
      'thread-id': message.tag,
    },
    url: message.url,
  })
}

/** `apns-collapse-id` holds 64 bytes: a longer tag goes by its hash. */
async function collapseId(tag: string): Promise<string> {
  const bytes = new TextEncoder().encode(tag)
  if (bytes.length <= 64 && /^[\x21-\x7e]+$/.test(tag)) return tag
  const digest = await crypto.subtle.digest('SHA-256', bytes)
  return [...new Uint8Array(digest)]
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('')
}

export interface ApnsSender {
  config: ApnsConfig
  /** The provider token to sign requests with (./apnsToken). */
  token: (environment: ApnsEnvironment) => Promise<string>
}

/** Apple is asked for at most this long. */
const TIMEOUT_MS = 5000

/** 400s that mean this device token will never work (410 always does). */
const DEAD = new Set(['BadDeviceToken', 'DeviceTokenNotForTopic'])

/**
 * Send one notification. `gone`: Apple says the device token is dead, so
 * forget it (the app registers again at its next launch). A phone in an
 * environment with no key is `failed` without a report: it's switched off.
 */
export async function sendApns(
  phone: { environment: ApnsEnvironment; token: string },
  message: PushMessage,
  { config, token }: ApnsSender,
  options: {
    ttlSeconds?: number
    onFailed?: (failure: PushFailure) => void
  } = {},
): Promise<PushResult> {
  if (!config.keys[phone.environment]) return 'failed'
  const host = APNS_HOSTS[phone.environment]
  const authorization = `bearer ${await token(phone.environment)}`
  const collapse = await collapseId(message.tag)
  const { res, answer } = await withDeadline(TIMEOUT_MS, async (signal) => {
    const response = await fetch(`https://${host}/3/device/${phone.token}`, {
      method: 'POST',
      headers: {
        authorization,
        'apns-topic': config.topic,
        'apns-push-type': 'alert',
        'apns-priority': message.quiet ? '5' : '10',
        'apns-expiration': String(
          Math.floor(Date.now() / 1000) + (options.ttlSeconds ?? 600),
        ),
        'apns-collapse-id': collapse,
        'content-type': 'application/json',
      },
      body: apnsPayload(message),
      signal,
    })
    return { res: response, answer: await response.text() }
  })
  if (res.ok) return 'sent'
  const reason = reasonOf(answer)
  if (res.status === 410 || (res.status === 400 && DEAD.has(reason)))
    return 'gone'
  // Never the device token: it's the phone's address.
  const failure = { status: res.status, service: host, reason }
  console.warn('[push] not sent', failure)
  options.onFailed?.(failure)
  return 'failed'
}

export function reasonOf(answer: string): string {
  try {
    const { reason } = JSON.parse(answer) as { reason?: unknown }
    if (typeof reason === 'string' && /^\w{1,60}$/.test(reason)) return reason
  } catch {
    // Not APNs' own answer.
  }
  return 'no reason'
}
