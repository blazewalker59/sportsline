/**
 * Offers an iPhone's Alert to its Viewer's LiveCard, which lights the card
 * with it or sends the ordinary Alert itself (docs/adr/0017). Server only.
 */

import { cardEndpoints, cardOf } from './phones'
import type { CardMoment } from './LiveCard'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { PushResult } from '@/lib/push/webpush'
import { safeMessage } from '@/lib/ops/redact'

/** Longer than a LiveCard takes with Apple at its slowest. */
const GIVE_UP_MS = 25_000

/** Null: not a phone with cards, or no answer. The caller sends the Alert. */
export type CardSender = (
  viewerId: string,
  moment: CardMoment,
) => Promise<PushResult | null>

/**
 * For one delivery. `ready` is the Game's facts on their way to the cards:
 * waited for first, so a card never lights on a touchdown with the old score.
 */
export function cardSender(
  env: CloudflareEnv,
  db: Database,
  ready: Promise<unknown> = Promise.resolve(),
): CardSender {
  const asked = new Map<string, Promise<Set<string>>>()
  return async (viewerId, moment) => {
    if (!cardOf(env, viewerId)) return null
    let endpoints = asked.get(viewerId)
    if (!endpoints) {
      endpoints = cardEndpoints(db, [viewerId]).catch((error: unknown) => {
        console.warn('[live-card] phones unread', safeMessage(error))
        return new Set<string>()
      })
      asked.set(viewerId, endpoints)
    }
    if (!(await endpoints).has(moment.endpoint)) return null
    const ask = async () => {
      await ready.catch(() => undefined)
      const send = () => cardOf(env, viewerId)!.moment(viewerId, moment)
      // Once more with the same id: a LiveCard that did send it says so.
      return send().catch(send)
    }
    let timer: ReturnType<typeof setTimeout> | undefined
    try {
      return await Promise.race([
        ask(),
        new Promise<null>((resolve) => {
          timer = setTimeout(() => resolve(null), GIVE_UP_MS)
        }),
      ])
    } catch (error) {
      // Better twice than not at all.
      console.warn('[live-card] moment unanswered', safeMessage(error))
      return null
    } finally {
      clearTimeout(timer)
    }
  }
}
