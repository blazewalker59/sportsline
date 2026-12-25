/**
 * Send one Alert to one of a Viewer's devices, a browser (Web Push) or
 * their iPhone (APNs): what every sender of Alerts calls. Server only.
 */

import { apnsConfig, phoneOf, sendApns } from './apns'
import { providerTokens } from './apnsToken'
import { sendPush } from './webpush'
import type { ApnsSender, PushMessage } from './apns'
import type {
  PushFailure,
  PushResult,
  PushSubscriptionRecord,
  VapidKeys,
} from './webpush'
import type { CloudflareEnv } from '@/lib/db'

/** What this deployment can send with; null where it isn't configured. */
export interface AlertSenders {
  web: VapidKeys | null
  phone: ApnsSender | null
}

export function vapidKeys(env: CloudflareEnv): VapidKeys | null {
  if (!env.VAPID_PUBLIC_KEY || !env.VAPID_PRIVATE_JWK) return null
  return {
    publicKey: env.VAPID_PUBLIC_KEY,
    privateJwk: env.VAPID_PRIVATE_JWK,
    subject: env.VAPID_SUBJECT ?? 'https://sportsline.dev',
  }
}

/** Null when Alerts aren't configured at all. */
export function alertSenders(env: CloudflareEnv): AlertSenders | null {
  const web = vapidKeys(env)
  const config = apnsConfig(env)
  if (!web && !config) return null
  return {
    web,
    phone: config && { config, token: providerTokens(env, config) },
  }
}

/** `failed`, unreported, for a device whose sender isn't configured. */
export function sendAlert(
  device: PushSubscriptionRecord,
  message: PushMessage,
  senders: AlertSenders,
  options: {
    ttlSeconds?: number
    /** Web Push's Topic: replaces an undelivered Alert (APNs uses the tag). */
    topic?: string
    onFailed?: (failure: PushFailure) => void
  } = {},
): Promise<PushResult> {
  const phone = phoneOf(device.endpoint)
  if (phone)
    return senders.phone
      ? sendApns(phone, message, senders.phone, options)
      : Promise.resolve('failed')
  return senders.web
    ? sendPush(device, JSON.stringify(message), senders.web, options)
    : Promise.resolve('failed')
}
