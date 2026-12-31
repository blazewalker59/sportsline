/**
 * Reporting errors (docs/adr/0005): every failure in a job, sync or
 * request lands here. It's logged for Workers Logs, grouped by what went
 * wrong in `error_events` (counts, first and last seen, the latest
 * details) for the health page, and a new or returning kind pushes the
 * admins. Reporting never throws: a broken reporter must not break the
 * work it reports on. What's logged, kept and pushed is only an error's
 * shape (./redact). Server only.
 */

import { and, eq, inArray, isNull, sql } from 'drizzle-orm'
import { safeContext, safeMessage } from './redact'
import type { CloudflareEnv } from '@/lib/db'
import { dbFromD1 } from '@/lib/db'
import { errorEvents, pushSubscriptions, user } from '@/lib/db/schema'
import { vapidKeys } from '@/lib/push/send'
import { sendPush } from '@/lib/push/webpush'

/** Push the admins about one kind of error at most this often. */
const NOTIFY_EVERY_MS = 6 * 3_600_000

export type OwnerEnv = Pick<CloudflareEnv, 'OWNER_EMAILS' | 'ADMIN_EMAILS'>

export type OpsEnv = Pick<
  CloudflareEnv,
  | 'DB'
  | 'OWNER_EMAILS'
  | 'ADMIN_EMAILS'
  | 'VAPID_PUBLIC_KEY'
  | 'VAPID_PRIVATE_JWK'
  | 'VAPID_SUBJECT'
>

export { messageOf } from './redact'

/**
 * What kind of error this is: its scope and message with the parts that
 * vary (ids, numbers, quoted values) taken out, so repeats group together.
 * A URL counts only by its host: one Source refusing (ESPN's scoreboards
 * for three Leagues, NHL.com's skater and goalie lists) is one kind, and
 * one push, not one per path.
 */
export function fingerprintOf(scope: string, message: string): string {
  const shape = message
    .replace(/https?:\/\/[^\s"'<>()]+/g, (url) => `${originOf(url)}/…`)
    .replace(/"[^"]*"|'[^']*'/g, '"…"')
    // Ids: long runs of letters and digits with a digit in them.
    .replace(/[A-Za-z0-9]*\d[A-Za-z0-9]*/g, (t) => (t.length >= 8 ? '#' : t))
    .replace(/\d+/g, '#')
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, 160)
  return `${scope}:${shape}`
}

function originOf(url: string): string {
  try {
    return new URL(url).origin
  } catch {
    return url.split(/[/?#]/, 3).join('/')
  }
}

export async function reportError(
  env: OpsEnv,
  scope: string,
  error: unknown,
  context: Record<string, unknown> = {},
  /**
   * Push the admins about it (at most every few hours); else only log.
   * `notifyAfter`: push only once this kind has been seen that many times.
   */
  {
    notify = true,
    notifyAfter = 1,
  }: { notify?: boolean; notifyAfter?: number } = {},
): Promise<void> {
  // Before it goes anywhere: an error can quote what somebody holds.
  const message = safeMessage(error)
  const kept = safeContext({
    ...context,
    stack: error instanceof Error ? error.stack?.slice(0, 2000) : undefined,
  })
  console.error(`[${scope}] ${message}`, { ...kept, scope })
  try {
    const db = dbFromD1(env.DB)
    const now = new Date().toISOString()
    const fingerprint = fingerprintOf(scope, message)
    const row = await db
      .insert(errorEvents)
      .values({
        fingerprint,
        scope,
        message,
        count: 1,
        firstAt: now,
        lastAt: now,
        context: kept,
      })
      .onConflictDoUpdate({
        target: errorEvents.fingerprint,
        set: {
          count: sql`${errorEvents.count} + 1`,
          lastAt: now,
          message,
          context: kept,
        },
      })
      .returning()
      .get()
    const quiet =
      !notify ||
      row.count < notifyAfter ||
      (row.notifiedAt !== null &&
        Date.now() - Date.parse(row.notifiedAt) < NOTIFY_EVERY_MS)
    if (!quiet) {
      await db
        .update(errorEvents)
        .set({ notifiedAt: now })
        .where(sql`${errorEvents.fingerprint} = ${fingerprint}`)
      await notifyAdmins(env, {
        title: `ERROR · ${scope}`,
        body: `${row.count > 1 ? `×${row.count} · ` : ''}${message}`,
      })
    }
  } catch (failure) {
    console.error('[ops] reporting failed', { failure: safeMessage(failure) })
  }
}

/** Push the admins' devices (the health page opens from it). */
async function notifyAdmins(
  env: OpsEnv,
  message: { title: string; body: string },
): Promise<void> {
  const emails = adminEmails(env)
  const keys = vapidKeys(env as CloudflareEnv)
  if (emails.length === 0 || !keys) return
  const devices = await dbFromD1(env.DB)
    .select({
      endpoint: pushSubscriptions.endpoint,
      p256dh: pushSubscriptions.p256dh,
      auth: pushSubscriptions.auth,
    })
    .from(pushSubscriptions)
    .innerJoin(user, eq(user.id, pushSubscriptions.viewerId))
    .where(
      and(
        inArray(sql`lower(${user.email})`, emails),
        // Their browsers: the health page is only on the web.
        isNull(pushSubscriptions.tokenId),
      ),
    )
  await Promise.allSettled(
    devices.map((d) =>
      sendPush(
        d,
        JSON.stringify({
          ...message,
          url: '/admin',
          tag: 'sportsline-ops',
          final: false,
        }),
        keys,
        { topic: 'ops' },
      ),
    ),
  )
}

/**
 * The admins' emails, lower-cased: the OWNER_EMAILS secret, so nobody's
 * address is in this public repo. ADMIN_EMAILS is what it was before, read
 * only while there's no secret.
 */
export function adminEmails(env: OwnerEnv) {
  return (env.OWNER_EMAILS || env.ADMIN_EMAILS || '')
    .split(',')
    .map((s) => s.trim().toLowerCase())
    .filter(Boolean)
}

export function isAdmin(
  env: OwnerEnv,
  email: string | null | undefined,
): boolean {
  // Plain ASCII only: other letters can lower-case into it (the Kelvin sign
  // is a "k"), and would make someone else's address read as an admin's.
  if (!email || !/^[\x21-\x7e]+$/.test(email)) return false
  return adminEmails(env).includes(email.toLowerCase())
}
