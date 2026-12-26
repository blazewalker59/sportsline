/**
 * Live Activity pushes to Apple (docs/adr/0017): the request, and what its
 * answer proves. Apple taking a push never proves a phone showed it: only
 * the app sending back the card's update token does. Server only.
 */

import type { ApnsEnvironment, ApnsSender } from '@/lib/push/apns'
import { APNS_HOSTS, reasonOf } from '@/lib/push/apns'
import { withDeadline } from '@/lib/sources/pool'

/** The app's ActivityAttributes type, exactly. */
export const ATTRIBUTES_TYPE = 'SportslineCard'
const TIMEOUT_MS = 5_000

export interface CardPush {
  environment: ApnsEnvironment
  /** A start token or a card's update token. Never logged. */
  token: string
  priority: 5 | 10
  /** How long Apple may keep trying. */
  ttlSeconds: number
  aps: Record<string, unknown>
}

export type CardAnswer =
  /** Apple took it. */
  | { outcome: 'taken' }
  /** The token is dead: the card, or for a start the phone, is gone. */
  | { outcome: 'dead'; status: number; reason: string }
  /** Apple said no, so nothing was shown. */
  | { outcome: 'refused'; status: number; reason: string }
  /** No answer: it may have been shown. */
  | { outcome: 'unknown'; reason: string }

const DEAD = new Set(['BadDeviceToken', 'DeviceTokenNotForTopic'])

export async function pushCard(
  push: CardPush,
  { config, token }: ApnsSender,
): Promise<CardAnswer> {
  if (!config.keys[push.environment])
    return { outcome: 'refused', status: 0, reason: 'no key' }
  let authorization: string
  try {
    authorization = `bearer ${await token(push.environment)}`
  } catch {
    return { outcome: 'refused', status: 0, reason: 'no provider token' }
  }
  try {
    const { status, answer } = await withDeadline(
      TIMEOUT_MS,
      async (signal) => {
        const res = await fetch(
          `https://${APNS_HOSTS[push.environment]}/3/device/${push.token}`,
          {
            method: 'POST',
            headers: {
              authorization,
              'apns-topic': `${config.topic}.push-type.liveactivity`,
              'apns-push-type': 'liveactivity',
              'apns-priority': String(push.priority),
              'apns-expiration': String(
                Math.floor(Date.now() / 1000) + push.ttlSeconds,
              ),
              'content-type': 'application/json',
            },
            body: JSON.stringify({ aps: push.aps }),
            signal,
          },
        )
        return { status: res.status, answer: await res.text() }
      },
    )
    if (status >= 200 && status < 300) return { outcome: 'taken' }
    const reason = reasonOf(answer)
    return {
      outcome:
        status === 410 || (status === 400 && DEAD.has(reason))
          ? 'dead'
          : 'refused',
      status,
      reason,
    }
  } catch (error) {
    // Only the error's name: its message can quote the address.
    return {
      outcome: 'unknown',
      reason: error instanceof Error ? error.name : 'Error',
    }
  }
}
