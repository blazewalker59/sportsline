/**
 * Whose Live Activity can run, and their settings (docs/adr/0014). The
 * Hark webhook is the owner's Worker secret (`HARK_WEBHOOK_URL`), so only
 * an admin (`ADMIN_EMAILS`) has one; `harkWebhookFor` is the one place
 * that decides, so a per-Viewer webhook (sealed like a Kalshi key, ADR
 * 0003) can slot in here later. Server-only.
 */

import { eq } from 'drizzle-orm'
import { isWebhookUrl } from './hark'
import type { LiveActivitySettings } from './schema'
import type { CloudflareEnv, Database } from '@/lib/db'
import { liveActivitySettings } from '@/lib/db/schema'
import { isAdmin } from '@/lib/ops/errors'

/** The Hark webhook for this Viewer, or null: never logged, never sent. */
export function harkWebhookFor(
  env: Pick<CloudflareEnv, 'ADMIN_EMAILS' | 'HARK_WEBHOOK_URL'>,
  viewer: { email: string | null | undefined },
): string | null {
  if (!isAdmin(env, viewer.email)) return null
  const url = env.HARK_WEBHOOK_URL?.trim()
  return url && isWebhookUrl(url) ? url : null
}

/** Whether this Viewer may see and change Live Activity settings. */
export function mayUseLiveActivity(
  env: Pick<CloudflareEnv, 'ADMIN_EMAILS'>,
  viewer: { email: string | null | undefined },
): boolean {
  return isAdmin(env, viewer.email)
}

/** Until the owner turns it on, nothing is sent: off. */
export const DEFAULT_SETTINGS: LiveActivitySettings = {
  mode: 'off',
  pinnedGameId: null,
  pinnedLeagueRowId: null,
  style: 'hero',
}

export async function readSettings(
  db: Database,
  viewerId: string,
): Promise<LiveActivitySettings> {
  const row = await db
    .select()
    .from(liveActivitySettings)
    .where(eq(liveActivitySettings.viewerId, viewerId))
    .get()
  if (!row) return DEFAULT_SETTINGS
  return {
    mode: row.mode,
    pinnedGameId: row.pinnedGameId ?? null,
    pinnedLeagueRowId: row.pinnedLeagueRowId ?? null,
    style: row.style,
  }
}

export async function writeSettings(
  db: Database,
  viewerId: string,
  settings: LiveActivitySettings,
): Promise<void> {
  const values = { ...settings, updatedAt: new Date().toISOString() }
  await db
    .insert(liveActivitySettings)
    .values({ viewerId, ...values })
    .onConflictDoUpdate({ target: liveActivitySettings.viewerId, set: values })
}
