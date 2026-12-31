/**
 * API tokens for Agents (docs/adr/0007): a Viewer creates one, sees it
 * once, and gives it to their Agent; we keep only its SHA-256 hash.
 */

import { and, eq, isNull, lt, sql } from 'drizzle-orm'
import type { z } from 'zod'
import type { tokenScopeSchema } from '@/lib/api/schemas'
import type { Database } from '@/lib/db'
import { apiTokens } from '@/lib/db/schema'
import { forgetPhone } from '@/lib/push/phones'
import { forgetCardPhone } from '@/lib/liveCard/phones'

/** Marks a Sportsline token, so a leaked one is easy to spot and scan for. */
const TOKEN_PREFIX = 'sl_'
/** How much of a token is shown on screen to tell tokens apart. */
const SHOWN_CHARS = 10
/** Don't rewrite last_used_at more often than this. */
const TOUCH_EVERY_MS = 60_000
/**
 * A native app nobody has opened in this long is signed out: a phone lost
 * or given away doesn't stay signed in for good. Every use starts it again,
 * so it never happens to anyone using the app.
 */
export const UNUSED_DEVICE_MS = 180 * 86_400_000

const unusedSince = (now: Date) =>
  new Date(now.getTime() - UNUSED_DEVICE_MS).toISOString()

/**
 * What a token may do. `read` always. An Agent's `trade` lets it propose
 * Kalshi orders over /mcp (docs/adr/0008). A device's scopes are what its
 * Mac app may do over /api/v1 (docs/adr/0013, "Actions from native"):
 * `account` (Follows, Reactions, Read Marker, League order), `trade`
 * (cash out, approving Agents' trades) and `roster` (ESPN roster moves).
 */
export type TokenScope = z.output<typeof tokenScopeSchema>

/** A new Mac app's: no money and no external accounts until the Viewer says. */
export const DEVICE_DEFAULT_SCOPES: Array<TokenScope> = ['read', 'account']

/** What the Viewer switches on or off per Mac on the Agents page. */
export const DEVICE_OPT_IN_SCOPES = ['trade', 'roster'] as const
export type DeviceOptInScope = (typeof DEVICE_OPT_IN_SCOPES)[number]

/** The scopes a token works with on /api/v1. */
export function apiScopes(caller: Pick<Caller, 'kind' | 'scopes'>) {
  // An Agent's `trade` is for proposing over /mcp: on /api/v1 it reads.
  return caller.kind === 'device' ? caller.scopes : (['read'] as const)
}

/**
 * Who a token is for: an Agent (made on the Agents page; /mcp and
 * /api/v1), or a device a native app signed in on (made by
 * /native/connect; /api/v1 and /live, never /mcp). docs/adr/0013.
 */
export type TokenKind = 'agent' | 'device'

/** A new random token: "sl_" and 32 random bytes, base64url. */
export function newToken(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(32))
  const base64 = btoa(String.fromCharCode(...bytes))
  return (
    TOKEN_PREFIX +
    base64.replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '')
  )
}

export async function hashToken(token: string): Promise<string> {
  const digest = await crypto.subtle.digest(
    'SHA-256',
    new TextEncoder().encode(token),
  )
  return [...new Uint8Array(digest)]
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('')
}

/** The token from an `Authorization: Bearer …` header, if it's one of ours. */
export function bearerToken(header: string | null): string | null {
  const match = /^Bearer\s+(\S+)$/i.exec(header ?? '')
  const token = match?.[1] ?? null
  return token?.startsWith(TOKEN_PREFIX) ? token : null
}

/** Store a new token for a Viewer; returns it, the only time it's seen. */
export async function createToken(
  db: Database,
  viewerId: string,
  name: string,
  scopes: Array<TokenScope> = ['read'],
  now = new Date(),
  kind: TokenKind = 'agent',
  /** Its id, when the caller needs one it chose (native/connect.ts). */
  id: string = crypto.randomUUID(),
  token: string = newToken(),
): Promise<{ id: string; token: string }> {
  await db.insert(apiTokens).values({
    id,
    viewerId,
    name,
    tokenHash: await hashToken(token),
    prefix: token.slice(0, SHOWN_CHARS),
    // A device starts with the defaults; only the Viewer's session widens
    // them (setDeviceScopes), never the device itself.
    scopes:
      kind === 'device'
        ? DEVICE_DEFAULT_SCOPES
        : scopes.filter((s) => s === 'read' || s === 'trade'),
    kind,
    createdAt: now.toISOString(),
  })
  return { id, token }
}

/**
 * The Mac app an action came from, kept on what it did (cash outs, roster
 * moves, trade decisions) for the record; the web's are null.
 */
export interface Device {
  tokenId: string
  name: string
}

export interface Caller {
  tokenId: string
  /** What the Viewer called the token: how its Agent is named to them. */
  agentName: string
  viewerId: string
  scopes: Array<TokenScope>
  kind: TokenKind
}

/** Whose token this is and what it may do, or null if unknown or revoked. */
export async function verifyToken(
  db: Database,
  token: string,
  now = new Date(),
): Promise<Caller | null> {
  const row = await db
    .select()
    .from(apiTokens)
    .where(
      and(
        eq(apiTokens.tokenHash, await hashToken(token)),
        isNull(apiTokens.revokedAt),
      ),
    )
    .get()
  if (!row) return null
  if (
    row.kind === 'device' &&
    (row.lastUsedAt ?? row.createdAt) < unusedSince(now)
  )
    return null
  const lastUsed = row.lastUsedAt ? Date.parse(row.lastUsedAt) : 0
  if (now.getTime() - lastUsed > TOUCH_EVERY_MS) {
    await db
      .update(apiTokens)
      .set({ lastUsedAt: now.toISOString() })
      .where(eq(apiTokens.id, row.id))
  }
  return {
    tokenId: row.id,
    agentName: row.name,
    viewerId: row.viewerId,
    scopes: row.scopes,
    kind: row.kind,
  }
}

/**
 * A native app signing itself out: its own token stops working at once, as
 * if revoked on the Agents page.
 */
export async function revokeDevice(
  db: Database,
  { tokenId, viewerId }: Pick<Caller, 'tokenId' | 'viewerId'>,
  now = new Date(),
): Promise<void> {
  await db.batch([
    db
      .update(apiTokens)
      .set({ revokedAt: now.toISOString() })
      .where(
        and(
          eq(apiTokens.id, tokenId),
          eq(apiTokens.viewerId, viewerId),
          eq(apiTokens.kind, 'device'),
          isNull(apiTokens.revokedAt),
        ),
      ),
    forgetPhone(db, tokenId),
    forgetCardPhone(db, tokenId),
  ])
}

/**
 * Sign out the devices nobody has used in UNUSED_DEVICE_MS (daily). Their
 * token is refused by then anyway; this stops their Alerts too. Whose they
 * were, so their cards can be told.
 */
export async function endUnusedDevices(
  db: Database,
  now = new Date(),
): Promise<Array<string>> {
  const unused = await db
    .select({ tokenId: apiTokens.id, viewerId: apiTokens.viewerId })
    .from(apiTokens)
    .where(
      and(
        eq(apiTokens.kind, 'device'),
        isNull(apiTokens.revokedAt),
        lt(
          sql`coalesce(${apiTokens.lastUsedAt}, ${apiTokens.createdAt})`,
          unusedSince(now),
        ),
      ),
    )
  for (const device of unused) await revokeDevice(db, device, now)
  return [...new Set(unused.map((d) => d.viewerId))]
}

/**
 * Switch a Mac app's opt-in scopes (`trade`, `roster`). Called only from
 * the Agents page, behind the Viewer's session: no /api/v1 route reaches
 * it, so a device token can never grant itself anything. Returns the
 * token's scopes, or null if it isn't one of the Viewer's working devices.
 */
export async function setDeviceScopes(
  db: Database,
  viewerId: string,
  tokenId: string,
  optIn: Partial<Record<DeviceOptInScope, boolean>>,
): Promise<Array<TokenScope> | null> {
  const row = await db
    .select({ scopes: apiTokens.scopes })
    .from(apiTokens)
    .where(
      and(
        eq(apiTokens.id, tokenId),
        eq(apiTokens.viewerId, viewerId),
        eq(apiTokens.kind, 'device'),
        isNull(apiTokens.revokedAt),
      ),
    )
    .get()
  if (!row) return null
  const on = new Set<TokenScope>(row.scopes)
  for (const scope of DEVICE_OPT_IN_SCOPES) {
    const want = optIn[scope]
    if (want === true) on.add(scope)
    if (want === false) on.delete(scope)
  }
  const ORDER: Array<TokenScope> = ['read', 'account', 'trade', 'roster']
  const scopes = ORDER.filter((s) => on.has(s))
  await db
    .update(apiTokens)
    .set({ scopes })
    .where(and(eq(apiTokens.id, tokenId), eq(apiTokens.viewerId, viewerId)))
  return scopes
}
