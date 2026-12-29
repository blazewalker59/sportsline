/**
 * The Viewer's devices for Alerts: save or remove a Web Push subscription,
 * and hand browsers the public key they subscribe with.
 */

import { createServerFn } from '@tanstack/react-start'
import { and, desc, eq, isNull, notInArray } from 'drizzle-orm'
import { z } from 'zod'
import { vapidKeys } from './send'
import { isPushEndpoint, sendPush } from './webpush'
import { alertLevelsInput, readAlertLevels, saveAlertLevels } from './levels'
import type { AlertLevels } from './alerts'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv, getDb } from '@/lib/db'
import { pushSubscriptions } from '@/lib/db/schema'
import { timeZoneOrNull } from '@/lib/time/format'

/** The VAPID public key browsers subscribe with; null when Alerts aren't configured. */
export const getPushKey = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler((): Promise<string | null> =>
    Promise.resolve(getCloudflareEnv().VAPID_PUBLIC_KEY ?? null),
  )

/** Devices a Viewer keeps Alerts on; saving one more drops the oldest. */
export const DEVICES_PER_VIEWER = 10

const endpointInput = z
  .string()
  .max(1000)
  .refine(isPushEndpoint, 'That isn’t a push service this app sends to.')

const subscriptionInput = z.object({
  endpoint: endpointInput,
  keys: z.object({
    p256dh: z.string().min(40).max(200),
    auth: z.string().min(16).max(100),
  }),
  timeZone: z.string().max(64).optional(),
})

export const savePushSubscription = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof subscriptionInput>) =>
    subscriptionInput.parse(data),
  )
  .handler(
    async ({
      data,
      context: { viewerId: id },
    }): Promise<{ confirmed: boolean; taken?: true }> => {
      const db = getDb()
      // An endpoint saved by another Viewer stays theirs: the browser must
      // subscribe afresh (a new endpoint) to move this device over.
      const saved = await db
        .insert(pushSubscriptions)
        .values({
          endpoint: data.endpoint,
          viewerId: id,
          p256dh: data.keys.p256dh,
          auth: data.keys.auth,
          createdAt: new Date().toISOString(),
          timeZone: timeZoneOrNull(data.timeZone),
        })
        .onConflictDoUpdate({
          target: pushSubscriptions.endpoint,
          set: {
            p256dh: data.keys.p256dh,
            auth: data.keys.auth,
            timeZone: timeZoneOrNull(data.timeZone),
          },
          setWhere: eq(pushSubscriptions.viewerId, id),
        })
        .returning({ endpoint: pushSubscriptions.endpoint })
      if (saved.length === 0) return { confirmed: false, taken: true }
      await db.delete(pushSubscriptions).where(
        and(
          eq(pushSubscriptions.viewerId, id),
          // Browsers only: iPhones are capped with their sign-ins.
          isNull(pushSubscriptions.tokenId),
          notInArray(
            pushSubscriptions.endpoint,
            db
              .select({ endpoint: pushSubscriptions.endpoint })
              .from(pushSubscriptions)
              .where(
                and(
                  eq(pushSubscriptions.viewerId, id),
                  isNull(pushSubscriptions.tokenId),
                ),
              )
              .orderBy(
                desc(pushSubscriptions.createdAt),
                desc(pushSubscriptions.endpoint),
              )
              .limit(DEVICES_PER_VIEWER),
          ),
        ),
      )
      // A confirmation on the device just enabled: proves the whole path
      // (browser → push service → Worker) works, right when it matters.
      const keys = vapidKeys(getCloudflareEnv())
      if (!keys) return { confirmed: false }
      const result = await sendPush(
        {
          endpoint: data.endpoint,
          p256dh: data.keys.p256dh,
          auth: data.keys.auth,
        },
        JSON.stringify({
          title: 'Alerts are on',
          url: '/',
          tag: 'sportsline-welcome',
        }),
        keys,
      ).catch(() => 'failed' as const)
      return { confirmed: result === 'sent' }
    },
  )

export const deletePushSubscription = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { endpoint: string }) =>
    z.object({ endpoint: z.string().max(1000) }).parse(data),
  )
  .handler(async ({ data, context: { viewerId: id } }) => {
    await getDb()
      .delete(pushSubscriptions)
      .where(
        and(
          eq(pushSubscriptions.endpoint, data.endpoint),
          eq(pushSubscriptions.viewerId, id),
        ),
      )
  })

// The levels live in ./levels, shared with /api/v1 (docs/adr/0013).
/** The Viewer's Alert levels for each source (defaults until changed). */
export const getAlertLevels = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<AlertLevels> =>
    readAlertLevels({ db, viewer }),
  )

export const setAlertLevels = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: AlertLevels) => alertLevelsInput.parse(data))
  .handler(({ data, context: { db, viewer } }): Promise<AlertLevels> =>
    saveAlertLevels({ db, viewer }, data),
  )
