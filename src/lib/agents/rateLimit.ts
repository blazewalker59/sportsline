/**
 * A limit on how often each API token may call /mcp and /api/v1
 * (docs/adr/0007): a fixed window of requests a minute, longer for a
 * native app's than an Agent's. Counted in the token's Viewer's
 * ViewerSync Durable Object (one per Viewer, so every Worker sees the
 * same count) in memory: an object idle long enough to be evicted has no
 * window left worth keeping.
 */

import type { Caller } from './tokens'
import type { CloudflareEnv } from '@/lib/db'

/** An Agent's token, across /mcp and /api/v1. */
export const MCP_REQUESTS_PER_MINUTE = 60
/** A native app's: opening it reads many routes at once. */
export const DEVICE_REQUESTS_PER_MINUTE = 180
/** How many of a native app's may be actions (POSTs). */
export const DEVICE_ACTIONS_PER_MINUTE = 60
const WINDOW_MS = 60_000

export interface RateWindow {
  start: number
  count: number
}

/**
 * Count one request for `key`: 0 if it's within the limit, else the
 * seconds until the window resets. Updates `windows`.
 */
export function hit(
  windows: Map<string, RateWindow>,
  key: string,
  now: number,
  limit = MCP_REQUESTS_PER_MINUTE,
  windowMs = WINDOW_MS,
): number {
  let w = windows.get(key)
  if (!w || now - w.start >= windowMs) {
    w = { start: now, count: 0 }
    windows.set(key, w)
  }
  w.count++
  return w.count > limit
    ? Math.max(1, Math.ceil((w.start + windowMs - now) / 1000))
    : 0
}

/** What a request counts against. */
export type Allowance = 'agent' | 'device' | 'device-action'

/**
 * Count one request by a token: 0, or the seconds to wait. An action counts
 * against the device's requests and its actions.
 */
export function hitAllowance(
  windows: Map<string, RateWindow>,
  tokenId: string,
  allowance: Allowance,
  now: number,
): number {
  if (allowance === 'agent') return hit(windows, tokenId, now)
  const all = hit(windows, tokenId, now, DEVICE_REQUESTS_PER_MINUTE)
  if (allowance === 'device') return all
  return Math.max(
    all,
    hit(windows, `${tokenId}:actions`, now, DEVICE_ACTIONS_PER_MINUTE),
  )
}

/** What a Viewer can ask to have read from their accounts now. */
export type Refresh = 'predictions' | 'fantasy'

/** How often each may be asked for, by a Viewer, across their devices. */
export const REFRESHES_PER_MINUTE = 4

/** Count a request by this caller's token: 0, or the seconds to wait. */
export async function rateLimit(
  env: Pick<CloudflareEnv, 'VIEWER_SYNC'>,
  caller: Pick<Caller, 'viewerId' | 'tokenId'>,
  allowance: Allowance,
): Promise<number> {
  return env.VIEWER_SYNC.get(
    env.VIEWER_SYNC.idFromName(caller.viewerId),
  ).hitRate(caller.tokenId, allowance)
}
