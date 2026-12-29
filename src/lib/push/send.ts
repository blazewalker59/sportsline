/**
 * Send one Alert to one of a Viewer's devices, a browser (Web Push) or
 * their iPhone (APNs): what every sender of Alerts calls. Server only.
 */

import { inArray } from 'drizzle-orm'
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
import type { CloudflareEnv, Database } from '@/lib/db'
import type { CardSender } from '@/lib/liveCard/send'
import { pushSubscriptions } from '@/lib/db/schema'
import { chunk } from '@/lib/live/identity'

/** What this deployment can send with; null where it isn't configured. */
export interface AlertSenders {
  web: VapidKeys | null
  phone: ApnsSender | null
  /** Offers an iPhone's Alert to its Live Activity first (docs/adr/0017). */
  cards?: CardSender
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

/**
 * `failed`, unreported, for a device whose sender isn't configured. One
 * that's `gone` is the caller's to forget (forgetDevices).
 */
export async function sendAlert(
  device: PushSubscriptionRecord,
  message: PushMessage,
  senders: AlertSenders,
  options: {
    ttlSeconds?: number
    /** Web Push's Topic: replaces an undelivered Alert (APNs uses the tag). */
    topic?: string
    onFailed?: (failure: PushFailure) => void
    /** What a Live Activity may show instead; without it, never one. */
    moment?: { viewerId: string; id: string; gameIds: Array<string> }
  } = {},
): Promise<PushResult> {
  const phone = phoneOf(device.endpoint)
  if (phone) {
    if (senders.cards && options.moment) {
      const { viewerId, id, gameIds } = options.moment
      const { endpoint } = device
      const result = await senders.cards(viewerId, {
        id,
        gameIds,
        endpoint,
        message,
      })
      if (result) return result
    }
    return senders.phone
      ? sendApns(phone, message, senders.phone, options)
      : 'failed'
  }
  return senders.web
    ? sendPush(device, JSON.stringify(message), senders.web, options)
    : 'failed'
}

/**
 * Dead devices, and any saved before endpoints were checked that isn't on a
 * push service (sendPush refuses those as gone, unsent). A hundred at a
 * time: D1 binds at most 100 parameters.
 */
export async function forgetDevices(
  db: Database,
  endpoints: Iterable<string>,
): Promise<void> {
  for (const part of chunk([...endpoints], 100))
    await db
      .delete(pushSubscriptions)
      .where(inArray(pushSubscriptions.endpoint, part))
}

/**
 * Send several devices an Alert at once, each its own message, and forget
 * the ones that are gone. One that fails doesn't hold up the others.
 */
export async function sendAlertToAll<T extends PushSubscriptionRecord>(
  db: Database,
  devices: ReadonlyArray<T>,
  message: (device: T) => PushMessage,
  senders: AlertSenders,
  options?: Parameters<typeof sendAlert>[3],
  /** Told of a device whose send threw rather than being answered. */
  onThrown?: (device: T) => void,
): Promise<void> {
  const results = await Promise.allSettled(
    devices.map((d) => sendAlert(d, message(d), senders, options)),
  )
  results.forEach((r, i) => {
    if (r.status === 'rejected') onThrown?.(devices[i])
  })
  await forgetDevices(
    db,
    devices.flatMap((d, i) => {
      const r = results[i]
      return r.status === 'fulfilled' && r.value === 'gone' ? [d.endpoint] : []
    }),
  )
}
