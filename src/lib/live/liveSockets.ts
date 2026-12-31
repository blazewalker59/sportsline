/**
 * Hang up on a sign-in that has ended (docs/api-v1.md, "Live updates"): its
 * `/live` sockets close with 4401, so nothing more reaches a device that's
 * signed out. Best effort: every request it makes is refused anyway.
 */

import type { CloudflareEnv } from '@/lib/db'
import { safeMessage } from '@/lib/ops/redact'

/** Whose sockets: one sign-in's, or everything a Viewer has open. */
export type Whose = { tokenId: string } | { viewerId: string }

export async function hangUp(
  env: Pick<CloudflareEnv, 'LIVE_HUB'>,
  whose: Whose,
): Promise<void> {
  const hub = env.LIVE_HUB as CloudflareEnv['LIVE_HUB'] | undefined
  try {
    await hub?.get(hub.idFromName('global')).hangUp(whose)
  } catch (error) {
    console.warn('[live] sockets not closed', safeMessage(error))
  }
}
