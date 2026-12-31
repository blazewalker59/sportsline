/**
 * A Viewer's API tokens for Agents (docs/adr/0007): list, create (the token
 * is shown once) and revoke. And trading (docs/adr/0008): the trade key,
 * its limits, and approving or rejecting what Agents propose.
 */

import { createServerFn } from '@tanstack/react-start'
import { and, desc, eq, isNull } from 'drizzle-orm'
import { z } from 'zod'
import { readTrading } from './trading'
import {
  approveProposal,
  decidedProposal,
  proposalIdInput,
  rejectProposal,
} from './decide'
import { createToken, setDeviceScopes } from './tokens'
import { CAP_LIMITS } from './caps'
import type { TradeView, TradingState } from './trading'
import type { TrendPickRow, TrendStats } from '@/lib/sharp/trendRecord'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { KalshiError, apiKeys } from '@/lib/kalshi/client'
import { importSigningKey } from '@/lib/kalshi/keys'
import { isTradeOnly } from '@/lib/kalshi/scopes'
import { seal } from '@/lib/kalshi/vault'
import { getCloudflareEnv } from '@/lib/db'
import {
  apiTokens,
  kalshiTradeKeys,
  liveActivityPhones,
  pushSubscriptions,
  tradeProposals,
} from '@/lib/db/schema'
import { viewerTrendRecord } from '@/lib/sharp/trendRecord'
import { UserError } from '@/lib/userError'
import { hangUp } from '@/lib/live/liveSockets'
import { tellCard } from '@/lib/liveCard/phones'

/** Enough for a few Agents; more is likely tokens nobody revoked. */
const MAX_ACTIVE_TOKENS = 10

export interface ApiTokenRow {
  id: string
  name: string
  prefix: string
  scopes: Array<string>
  /** An Agent's, or a Mac app's from its sign-in (docs/adr/0013). */
  kind: 'agent' | 'device'
  createdAt: string
  lastUsedAt: string | null
}

/** Your tokens that still work, newest first. */
export const getApiTokens = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(async ({ context: { db, viewerId } }): Promise<Array<ApiTokenRow>> =>
    db
      .select({
        id: apiTokens.id,
        name: apiTokens.name,
        prefix: apiTokens.prefix,
        scopes: apiTokens.scopes,
        kind: apiTokens.kind,
        createdAt: apiTokens.createdAt,
        lastUsedAt: apiTokens.lastUsedAt,
      })
      .from(apiTokens)
      .where(and(eq(apiTokens.viewerId, viewerId), isNull(apiTokens.revokedAt)))
      .orderBy(desc(apiTokens.createdAt)),
  )

/** A new token, returned this once and never again. */
export const createApiToken = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { name: string; trade?: boolean }) =>
    z
      .object({
        name: z.string().trim().min(1).max(60),
        trade: z.boolean().default(false),
      })
      .parse(data),
  )
  .handler(async ({ data, context: { db, viewerId } }) => {
    // Mac apps' tokens have their own allowance (src/lib/native/connect.ts).
    const active = await db
      .select({ id: apiTokens.id })
      .from(apiTokens)
      .where(
        and(
          eq(apiTokens.viewerId, viewerId),
          eq(apiTokens.kind, 'agent'),
          isNull(apiTokens.revokedAt),
        ),
      )
    if (active.length >= MAX_ACTIVE_TOKENS) {
      throw new UserError(
        `You have ${MAX_ACTIVE_TOKENS} tokens: revoke one to make another`,
      )
    }
    return createToken(
      db,
      viewerId,
      data.name,
      data.trade ? ['read', 'trade'] : ['read'],
    )
  })

/** Stop a token working, at once, withdrawing what its Agent proposed. */
export const revokeApiToken = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { id: string }) =>
    z.object({ id: z.string().min(1).max(64) }).parse(data),
  )
  .handler(async ({ data, context: { db, viewerId } }) => {
    const at = new Date().toISOString()
    await db.batch([
      db
        .update(apiTokens)
        .set({ revokedAt: at })
        .where(
          and(eq(apiTokens.id, data.id), eq(apiTokens.viewerId, viewerId)),
        ),
      db
        .update(tradeProposals)
        .set({ status: 'cancelled', decidedAt: at })
        .where(
          and(
            eq(tradeProposals.tokenId, data.id),
            eq(tradeProposals.viewerId, viewerId),
            eq(tradeProposals.status, 'pending'),
          ),
        ),
      // Another Viewer's token isn't revoked above, nor its phone here.
      db
        .delete(pushSubscriptions)
        .where(
          and(
            eq(pushSubscriptions.tokenId, data.id),
            eq(pushSubscriptions.viewerId, viewerId),
          ),
        ),
      db
        .delete(liveActivityPhones)
        .where(
          and(
            eq(liveActivityPhones.tokenId, data.id),
            eq(liveActivityPhones.viewerId, viewerId),
          ),
        ),
    ])
    const env = getCloudflareEnv()
    await tellCard(env, viewerId)
    await hangUp(env, { tokenId: data.id })
  })

/**
 * Switch what a Mac app may do beyond reading and the Viewer's own account
 * (docs/adr/0013, "Actions from native"): `trade` (cash out, approve
 * Agents' trades) and `roster` (ESPN roster moves). Session only, like
 * every server function: a device token can't reach this.
 */
export const setMacAppScopes = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { id: string; trade?: boolean; roster?: boolean }) =>
    z
      .object({
        id: z.string().min(1).max(64),
        trade: z.boolean().optional(),
        roster: z.boolean().optional(),
      })
      .parse(data),
  )
  .handler(async ({ data, context: { db, viewerId } }) => {
    const { id, ...optIn } = data
    const scopes = await setDeviceScopes(db, viewerId, id, optIn)
    if (!scopes) throw new UserError('No such Mac app.', 404)
    return scopes
  })

// ─── Trading (docs/adr/0008) ────────────────────────────────────────────────

export type { TradeView, TradingState } from './trading'

// The read lives in ./trading, shared with /api/v1 (docs/adr/0013).
export const getTrading = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewerId } }): Promise<TradingState> =>
    readTrading(db, viewerId),
  )

const Caps = z.object({
  maxOrderDollars: z.number().min(1).max(CAP_LIMITS.maxOrderDollars),
  maxDailyDollars: z.number().min(1).max(CAP_LIMITS.maxDailyDollars),
})

/**
 * Connect a Kalshi key for trading: it must sign a request Kalshi accepts,
 * and Kalshi must list it as able to trade but not move money.
 */
export const connectTradeKey = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator(
    (data: {
      keyId: string
      privateKey: string
      maxOrderDollars: number
      maxDailyDollars: number
    }) =>
      Caps.extend({
        keyId: z.string().trim().min(8).max(100),
        privateKey: z.string().min(64).max(10_000),
      }).parse(data),
  )
  .handler(async ({ data, context: { db, viewerId } }) => {
    const env = getCloudflareEnv()
    let signer
    try {
      signer = await importSigningKey(data.privateKey)
    } catch {
      throw new UserError(
        'That isn’t a private key Kalshi issues. Paste the whole key, including its BEGIN and END lines.',
      )
    }
    let keys
    try {
      keys = await apiKeys({ keyId: data.keyId, signer })
    } catch (error) {
      if (
        error instanceof KalshiError &&
        (error.status === 401 || error.status === 403)
      ) {
        throw new UserError(
          'Kalshi didn’t accept this key. Check the key ID matches the private key, and that the key has the Read scope.',
        )
      }
      throw new UserError('Couldn’t reach Kalshi to check the key. Try again.')
    }
    const key = keys.find((k) => k.api_key_id === data.keyId)
    if (!isTradeOnly(key?.scopes)) {
      throw new UserError(
        'Sportsline needs a key with exactly the Read and Trade scopes: one that can trade but never withdraw or transfer money. Create one in Kalshi with only those.',
      )
    }
    const sealed = await seal(env.KALSHI_ENCRYPTION_KEY, data.privateKey, {
      purpose: 'kalshi-trade',
      viewerId,
    })
    const row = {
      viewerId,
      keyId: data.keyId,
      keyType: signer.type,
      keyCiphertext: sealed.ciphertext,
      keyIv: sealed.iv,
      scopes: key!.scopes!,
      maxOrderDollars: data.maxOrderDollars,
      maxDailyDollars: Math.max(data.maxDailyDollars, data.maxOrderDollars),
      connectedAt: new Date().toISOString(),
    }
    await db
      .insert(kalshiTradeKeys)
      .values(row)
      .onConflictDoUpdate({ target: kalshiTradeKeys.viewerId, set: row })
  })

export const setTradeCaps = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { maxOrderDollars: number; maxDailyDollars: number }) =>
    Caps.parse(data),
  )
  .handler(async ({ data, context: { db, viewerId } }) => {
    await db
      .update(kalshiTradeKeys)
      .set({
        maxOrderDollars: data.maxOrderDollars,
        maxDailyDollars: Math.max(data.maxDailyDollars, data.maxOrderDollars),
      })
      .where(eq(kalshiTradeKeys.viewerId, viewerId))
  })

/** Forget the trade key; anything waiting on the Viewer is rejected. */
export const disconnectTradeKey = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .handler(async ({ context: { db, viewerId } }) => {
    await db
      .update(tradeProposals)
      .set({ status: 'rejected', decidedAt: new Date().toISOString() })
      .where(
        and(
          eq(tradeProposals.viewerId, viewerId),
          eq(tradeProposals.status, 'pending'),
        ),
      )
    await db
      .delete(kalshiTradeKeys)
      .where(eq(kalshiTradeKeys.viewerId, viewerId))
  })

/** Approve an Agent's proposal: the order is sent to Kalshi now. */
export const approveTradeProposal = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { id: string }) => proposalIdInput.parse(data))
  .handler(({ data, context: { db, viewerId } }) =>
    approveProposal(getCloudflareEnv(), db, viewerId, data.id),
  )

/**
 * A proposal once decided, as it stands; null while it still waits. The
 * web reads it when an approval's answer was lost, never approving again.
 */
export const getDecidedProposal = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { id: string }) => proposalIdInput.parse(data))
  .handler(
    async ({ data, context: { db, viewerId } }): Promise<TradeView | null> =>
      (await decidedProposal(db, viewerId, data.id)) ?? null,
  )

export const rejectTradeProposal = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { id: string }) => proposalIdInput.parse(data))
  .handler(async ({ data, context: { db, viewerId } }) => {
    await rejectProposal(db, viewerId, data.id)
  })

// ─── find_bet record (docs/adr/0009) ────────────────────────────────────────

export interface BetRecordView {
  stats: TrendStats
  recent: Array<TrendPickRow>
}

/** What came of find_bet's picks: placed or not, and how they did. */
export const getBetRecord = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(async ({ context: { db, viewerId } }): Promise<BetRecordView> => {
    const { stats, picks } = await viewerTrendRecord(db, viewerId)
    return {
      stats,
      recent: [...picks]
        .sort((a, b) => b.createdAt.localeCompare(a.createdAt))
        .slice(0, 15),
    }
  })
