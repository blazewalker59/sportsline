/**
 * Kalshi over HTTP for the signed-in Viewer: connect a read-only key,
 * disconnect, and sync now. Predictions are read in predictionViews.ts,
 * one Prediction's detail in predictionDetail.ts.
 */

import { createServerFn } from '@tanstack/react-start'
import { eq } from 'drizzle-orm'
import { z } from 'zod'
import { KalshiError, apiKeys } from './client'
import { importSigningKey } from './keys'
import { isReadOnly } from './scopes'
import { refreshPrices, syncAccount } from './sync'
import { seal } from './vault'
import { readKalshiConnection } from './read'
import { setChangeDisplayAs } from './changeDisplay'
import type { KalshiConnection } from './read'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv } from '@/lib/db'
import { kalshiAccounts, predictions } from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'
import { refreshPredictions } from '@/lib/live/refreshNow'
import { startViewerSync } from '@/lib/live/startViewerSync'
import { UserError } from '@/lib/userError'

export type { ChangeDisplay, KalshiConnection } from './read'

// The read lives in ./read, shared with /api/v1 (docs/adr/0013).
export const getKalshiConnection = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<KalshiConnection | null> =>
    readKalshiConnection({ db, viewer }),
  )

/**
 * Connect a Kalshi account with a read-only key (docs/adr/0003): the key
 * must sign a request Kalshi accepts, and Kalshi must list it as
 * read-only. Its private half is sealed before it's stored.
 */
export const connectKalshi = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { keyId: string; privateKey: string }) =>
    z
      .object({
        keyId: z.string().trim().min(8).max(100),
        privateKey: z.string().min(64).max(10_000),
      })
      .parse(data),
  )
  .handler(
    async ({ data, context: { db, viewerId } }): Promise<KalshiConnection> => {
      const env = getCloudflareEnv()
      let signer
      try {
        signer = await importSigningKey(data.privateKey)
      } catch {
        throw new UserError(
          'That isn’t a private key Kalshi issues. Paste the whole key, including its BEGIN and END lines.',
        )
      }
      const account = { keyId: data.keyId, signer }
      let keys
      try {
        keys = await apiKeys(account)
      } catch (error) {
        if (
          error instanceof KalshiError &&
          (error.status === 401 || error.status === 403)
        ) {
          throw new UserError(
            'Kalshi didn’t accept this key. Check the key ID matches the private key.',
          )
        }
        throw new UserError(
          'Couldn’t reach Kalshi to check the key. Try again.',
        )
      }
      const key = keys.find((k) => k.api_key_id === data.keyId)
      if (!isReadOnly(key?.scopes)) {
        throw new UserError(
          'This key can trade. Sportsline only accepts read-only keys: create one with only the Read scope in Kalshi.',
        )
      }
      const sealed = await seal(env.KALSHI_ENCRYPTION_KEY, data.privateKey, {
        purpose: 'kalshi-read',
        viewerId,
      })
      const now = new Date().toISOString()
      const row = {
        viewerId,
        keyId: data.keyId,
        keyType: signer.type,
        keyCiphertext: sealed.ciphertext,
        keyIv: sealed.iv,
        scopes: key!.scopes!,
        status: 'ok' as const,
        lastError: null,
        connectedAt: now,
        syncedAt: null,
        changeDisplay: 'dollars' as const,
      }
      await db
        .insert(kalshiAccounts)
        .values(row)
        .onConflictDoUpdate({ target: kalshiAccounts.viewerId, set: row })
      // First sync now, so Predictions appear straight away.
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
    },
  )

/** Show Prediction cards' profit or loss in dollars or percent return. */
export const setChangeDisplay = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { display: string }) =>
    z.object({ display: z.enum(['dollars', 'percent']) }).parse(data),
  )
  .handler(async ({ data, context: { db, viewer } }) => {
    const saved = await setChangeDisplayAs(
      { db, viewer },
      { changeDisplay: data.display },
    )
    return saved.changeDisplay
  })

/** Forget the key and every Prediction read with it. */
export const disconnectKalshi = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .handler(async ({ context: { db, viewerId } }) => {
    // In one batch: a failure halfway can't leave the key behind.
    await db.batch([
      db.delete(predictions).where(eq(predictions.viewerId, viewerId)),
      db.delete(kalshiAccounts).where(eq(kalshiAccounts.viewerId, viewerId)),
    ])
  })

export const syncKalshiNow = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  // The cash out it follows, if it follows one (./cashOutServer).
  .validator((data?: { cashOutId: string }) =>
    z.object({ cashOutId: z.uuid() }).optional().parse(data),
  )
  .handler(({ data, context: { viewerId } }) =>
    refreshPredictions(getCloudflareEnv(), viewerId, data?.cashOutId),
  )
