/**
 * The iPhones that can show a card, and what the app says about them
 * (docs/api-v1.md, "The Live Activity"). A phone counts only while its
 * Alerts are on too: they're the fallback, and one switch in the app runs
 * both. Server only.
 */

import { and, eq, inArray, isNull, ne, sql } from 'drizzle-orm'
import { cardsOn } from './switch'
import type { z } from 'zod'
import type {
  cardPhoneInput,
  cardPhoneSchema,
  cardShowInput,
  cardStartTokenInput,
  currentCardSchema,
} from './schema'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { ViewerContext } from '@/lib/viewer/context'
import type { ApnsEnvironment } from '@/lib/push/apns'
import { safeMessage } from '@/lib/ops/redact'
import { TooSoon } from '@/lib/userError'
import { apnsConfig } from '@/lib/push/apns'
import { chunk } from '@/lib/live/identity'
import {
  apiTokens,
  liveActivityPhones,
  pushSubscriptions,
} from '@/lib/db/schema'

type CardPhone = z.output<typeof cardPhoneSchema>

/**
 * The iPhone app's build from its User-Agent: iOS's own for the part that
 * looks after the card ("Sportsline/202612261842 CFNetwork/…"), or the rest
 * of the app's ("sportsline-ios/0.1.0 (build 202612261842)").
 */
export function appBuild(userAgent: string | null): string | null {
  const m =
    /^(?:Sportsline\/|sportsline-ios\/\S+ \(build )(\d{1,20})(?=[ )]|$)/.exec(
      userAgent ?? '',
    )
  return m && m[1]
}

/** A registered phone, with the endpoint its ordinary Alerts go to. */
export interface RegisteredPhone {
  tokenId: string
  environment: ApnsEnvironment
  startToken: string
  frequentUpdates: boolean
  ios: number
  endpoint: string
}

export async function registeredPhones(
  db: Database,
  viewerId: string,
): Promise<Array<RegisteredPhone>> {
  return db
    .select({
      tokenId: liveActivityPhones.tokenId,
      environment: liveActivityPhones.environment,
      startToken: liveActivityPhones.startToken,
      frequentUpdates: liveActivityPhones.frequentUpdates,
      ios: liveActivityPhones.ios,
      endpoint: pushSubscriptions.endpoint,
    })
    .from(liveActivityPhones)
    .innerJoin(
      pushSubscriptions,
      and(
        eq(pushSubscriptions.tokenId, liveActivityPhones.tokenId),
        eq(pushSubscriptions.viewerId, liveActivityPhones.viewerId),
      ),
    )
    .where(eq(liveActivityPhones.viewerId, viewerId))
}

/** These Viewers' phones whose Alerts go by their LiveCard, by endpoint. */
export async function cardEndpoints(
  db: Database,
  viewerIds: Iterable<string>,
): Promise<Set<string>> {
  const on = await cardsOn(db)
  const ids = [...new Set(viewerIds)].filter(on)
  const out = new Set<string>()
  for (const part of chunk(ids, 90)) {
    const rows = await db
      .select({ endpoint: pushSubscriptions.endpoint })
      .from(liveActivityPhones)
      .innerJoin(
        pushSubscriptions,
        eq(pushSubscriptions.tokenId, liveActivityPhones.tokenId),
      )
      .where(inArray(liveActivityPhones.viewerId, part))
    for (const r of rows) out.add(r.endpoint)
  }
  return out
}

export async function cardsAvailable(
  ctx: Pick<ViewerContext, 'db' | 'env' | 'viewer'>,
  environment: ApnsEnvironment,
): Promise<boolean> {
  return (
    Boolean(apnsConfig(ctx.env)?.keys[environment]) &&
    (await cardsOn(ctx.db))(ctx.viewer.id)
  )
}

export async function readCardPhone(
  ctx: ViewerContext,
  tokenId: string | null,
  environment: ApnsEnvironment,
): Promise<CardPhone> {
  const available = await cardsAvailable(ctx, environment)
  if (!available || !tokenId) return { available, on: false }
  const phones = await registeredPhones(ctx.db, ctx.viewer.id)
  return {
    available,
    on: phones.some(
      (p) => p.tokenId === tokenId && p.environment === environment,
    ),
  }
}

/** The card this phone should have up: the app ends any other. */
export async function readCurrentCard(
  ctx: ViewerContext,
  tokenId: string | null,
  { environment }: z.output<typeof cardPhoneInput>,
): Promise<z.output<typeof currentCardSchema>> {
  const phone = await readCardPhone(ctx, tokenId, environment)
  const card =
    phone.on && tokenId
      ? await cardOf(ctx.env, ctx.viewer.id)?.current(ctx.viewer.id, tokenId)
      : undefined
  return {
    ...phone,
    ...(card ?? NO_CARD),
  }
}

const NO_CARD = { cardId: null, timestamp: null, state: null, canShow: [] }

/** A card for the app to put up now, because the Viewer asked for it. */
export async function showCard(
  ctx: ViewerContext,
  tokenId: string,
  { environment, gameId }: z.output<typeof cardShowInput>,
): Promise<z.output<typeof currentCardSchema>> {
  const phone = await readCardPhone(ctx, tokenId, environment)
  const card = phone.on
    ? await cardOf(ctx.env, ctx.viewer.id)?.show(ctx.viewer.id, tokenId, gameId)
    : undefined
  if (card && 'wait' in card)
    throw new TooSoon(
      card.wait,
      'The card has been brought back a lot lately. Try again later.',
    )
  return { ...phone, ...(card ?? NO_CARD) }
}

/**
 * Keep this phone's start token in place of its last, if its Alerts are on.
 * One another sign-in holds moves here: it's the same phone.
 */
export async function saveCardPhone(
  ctx: ViewerContext,
  tokenId: string,
  input: z.output<typeof cardStartTokenInput>,
): Promise<CardPhone> {
  const { environment, startToken, frequentUpdates, ios } = input
  if (!(await cardsAvailable(ctx, environment)))
    return { available: false, on: false }
  const updatedAt = new Date().toISOString()
  const { db } = ctx
  await db.batch([
    db
      .delete(liveActivityPhones)
      .where(
        and(
          eq(liveActivityPhones.startToken, startToken),
          ne(liveActivityPhones.tokenId, tokenId),
        ),
      ),
    // From the sign-in's own row and its Alerts', so one revoked meanwhile,
    // or with its Alerts off, saves nothing.
    db
      .insert(liveActivityPhones)
      .select(
        db
          .select({
            tokenId: apiTokens.id,
            viewerId: apiTokens.viewerId,
            environment: sql<ApnsEnvironment>`${environment}`.as('environment'),
            startToken: sql<string>`${startToken}`.as('start_token'),
            frequentUpdates: sql<boolean>`${frequentUpdates ? 1 : 0}`.as(
              'frequent_updates',
            ),
            ios: sql<number>`${ios}`.as('ios'),
            updatedAt: sql<string>`${updatedAt}`.as('updated_at'),
          })
          .from(apiTokens)
          .innerJoin(
            pushSubscriptions,
            eq(pushSubscriptions.tokenId, apiTokens.id),
          )
          .where(
            and(
              eq(apiTokens.id, tokenId),
              eq(apiTokens.viewerId, ctx.viewer.id),
              eq(apiTokens.kind, 'device'),
              isNull(apiTokens.revokedAt),
            ),
          ),
      )
      .onConflictDoUpdate({
        target: liveActivityPhones.tokenId,
        set: { environment, startToken, frequentUpdates, ios, updatedAt },
      }),
  ])
  await tellCard(ctx.env, ctx.viewer.id, tokenId, input.revision ?? 3)
  return readCardPhone(ctx, tokenId, environment)
}

/** Forget a sign-in's phone: a statement, to run with its sign-out. */
export function forgetCardPhone(db: Database, tokenId: string) {
  return db
    .delete(liveActivityPhones)
    .where(eq(liveActivityPhones.tokenId, tokenId))
}

/**
 * A Viewer's phones changed: their LiveCard reads them again, and ends the
 * card of one that's gone. Best effort: it also looks every ten minutes
 * while it has a card or a Game.
 */
export async function tellCard(
  env: CloudflareEnv,
  viewerId: string,
  tokenId?: string,
  revision?: number,
): Promise<void> {
  try {
    await cardOf(env, viewerId)?.phonesChanged(viewerId, tokenId, revision)
  } catch (error) {
    console.warn('[live-card] not told of a phone', safeMessage(error))
  }
}

/** A Viewer's LiveCard. Undefined where this deployment has none. */
export function cardOf(env: CloudflareEnv, viewerId: string) {
  const cards = env.LIVE_CARD as CloudflareEnv['LIVE_CARD'] | undefined
  return cards?.get(cards.idFromName(viewerId))
}
