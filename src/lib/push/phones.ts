/**
 * The iPhone app's Alerts, on or off for the phone asking (docs/api-v1.md,
 * "Alerts on the iPhone"): its APNs device token, kept with the API token
 * it signed in with. It goes when that phone signs out, is revoked, or is
 * retired (forgetPhone), and when Apple says it's dead (./deliver).
 * Server only.
 */

import { and, eq, isNull, ne, sql } from 'drizzle-orm'
import { z } from 'zod'
import { APNS_ENVIRONMENTS, apnsConfig, phoneEndpoint } from './apns'
import type { ApnsEnvironment } from './apns'
import type { phoneAlertsSchema } from '@/lib/api/entitySchemas'
import type { Database } from '@/lib/db'
import type { ViewerContext } from '@/lib/viewer/context'
import { apiTokens, pushSubscriptions } from '@/lib/db/schema'
import { timeZoneOrNull } from '@/lib/time/format'

export const phoneAlertsInput = z.object({
  environment: z.enum(APNS_ENVIRONMENTS),
})

export const phoneTokenInput = phoneAlertsInput.extend({
  /** Apple doesn't promise its length. */
  token: z
    .string()
    .min(64)
    .max(200)
    .regex(/^(?:[0-9A-Fa-f]{2})+$/, 'Not a device token in hex'),
  /** Where the phone is (IANA), for a time an Alert says. */
  timeZone: z.string().max(64).optional(),
})

type PhoneAlerts = z.output<typeof phoneAlertsSchema>

const available = (ctx: ViewerContext, environment: ApnsEnvironment) =>
  Boolean(apnsConfig(ctx.env)?.keys[environment])

/** Whether Alerts can reach this phone, and whether they're on. */
export async function readPhoneAlerts(
  ctx: ViewerContext,
  tokenId: string | null,
  { environment }: z.output<typeof phoneAlertsInput>,
): Promise<PhoneAlerts> {
  if (!tokenId || !available(ctx, environment))
    return { available: available(ctx, environment), on: false }
  const row = await ctx.db
    .select({ endpoint: pushSubscriptions.endpoint })
    .from(pushSubscriptions)
    .where(eq(pushSubscriptions.tokenId, tokenId))
    .get()
  return {
    available: true,
    on: row?.endpoint.startsWith(phoneEndpoint(environment, '')) ?? false,
  }
}

/**
 * Keep this phone's device token, in place of its last one. A device token
 * another sign-in holds moves here: it's the same phone, and whoever is
 * signed in on it now gets the Alerts.
 */
export async function savePhone(
  ctx: ViewerContext,
  tokenId: string,
  { token, environment, timeZone }: z.output<typeof phoneTokenInput>,
): Promise<PhoneAlerts> {
  if (!available(ctx, environment)) return { available: false, on: false }
  const endpoint = phoneEndpoint(environment, token)
  const createdAt = new Date().toISOString()
  const zone = timeZoneOrNull(timeZone)
  await ctx.db.batch([
    ctx.db
      .delete(pushSubscriptions)
      .where(
        and(
          eq(pushSubscriptions.tokenId, tokenId),
          ne(pushSubscriptions.endpoint, endpoint),
        ),
      ),
    // From the API token's own row, so one revoked meanwhile saves nothing.
    ctx.db
      .insert(pushSubscriptions)
      .select(
        ctx.db
          .select({
            endpoint: sql<string>`${endpoint}`.as('endpoint'),
            viewerId: apiTokens.viewerId,
            p256dh: sql<string>`''`.as('p256dh'),
            auth: sql<string>`''`.as('auth'),
            createdAt: sql<string>`${createdAt}`.as('created_at'),
            tokenId: apiTokens.id,
            timeZone: sql<string | null>`${zone}`.as('time_zone'),
          })
          .from(apiTokens)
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
        target: pushSubscriptions.endpoint,
        set: { viewerId: ctx.viewer.id, tokenId, createdAt, timeZone: zone },
      }),
  ])
  return readPhoneAlerts(ctx, tokenId, { environment })
}

/** Forget a signed-in app's phone: a statement, to run with its sign-out. */
export function forgetPhone(db: Database, tokenId: string) {
  return db
    .delete(pushSubscriptions)
    .where(eq(pushSubscriptions.tokenId, tokenId))
}
