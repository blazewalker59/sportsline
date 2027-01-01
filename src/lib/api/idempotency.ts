/**
 * `Idempotency-Key` for `/api/v1` POSTs (docs/api-v1.md, docs/adr/0013
 * "Actions from native"). The first request with a key claims it (a
 * `pending` row) and runs; its answer is kept for 24 hours, and a retry
 * with the same key and body gets that answer back without running again.
 * A retry while the first is still running is told to wait (409); the same
 * key with a different request is refused (422).
 *
 * Not every answer is kept: our own failure (5xx) or an upstream that
 * didn't answer (`TryAgain`) hands the key back, so a retry with it runs
 * again, as a takeover. So does a claim whose Worker went away. A takeover
 * first asks whether the action already has its record (src/lib/api/v1.ts)
 * and answers with that, as it stands, rather than run again.
 *
 * The domain keeps its own guard under this one: a cash out's id is its
 * client order id and a roster move's id is the sheet's, so even a request
 * whose answer was never kept can't send twice.
 */

import { and, eq, lt } from 'drizzle-orm'
import type { Database } from '@/lib/db'
import { apiIdempotency } from '@/lib/db/schema'
import { sealer } from '@/lib/sealed/keys'

/** How long an answer is replayed. */
export const IDEMPOTENCY_TTL_MS = 24 * 60 * 60_000
/** A claim this old lost its Worker: a retry may take it over. */
const PENDING_STALE_MS = 2 * 60_000

/** 8–200 of `A–Z a–z 0–9 _ . : -`; a UUID is the usual choice. */
export const IDEMPOTENCY_KEY = /^[\w.:-]{8,200}$/

export interface IdempotentRequest {
  tokenId: string
  viewerId: string
  key: string
  /** `POST /api/v1/…`: a key belongs to one endpoint. */
  request: string
  bodyHash: string
}

export type Claim =
  /** `takeover`: the key was claimed before and never answered (or handed back). */
  | { kind: 'run'; takeover: boolean }
  | { kind: 'replay'; status: number; body: string }
  | { kind: 'busy' }
  | { kind: 'mismatch' }

export async function sha256(text: string): Promise<string> {
  const digest = await crypto.subtle.digest(
    'SHA-256',
    new TextEncoder().encode(text),
  )
  return [...new Uint8Array(digest)]
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('')
}

/** Claim a key, or say what became of the request that claimed it. */
export async function claimKey(
  db: Database,
  req: IdempotentRequest,
  now = new Date(),
): Promise<Claim> {
  // Answers past their 24 hours go (anyone's: the index makes it cheap).
  await db
    .delete(apiIdempotency)
    .where(
      lt(
        apiIdempotency.createdAt,
        new Date(now.getTime() - IDEMPOTENCY_TTL_MS).toISOString(),
      ),
    )
  const s = await sealer(db, req.viewerId)
  const claimed = await db
    .insert(apiIdempotency)
    .values(
      s.row(apiIdempotency, {
        ...req,
        status: 'pending' as const,
        createdAt: now.toISOString(),
      }),
    )
    .onConflictDoNothing()
    .returning({ key: apiIdempotency.key })
  if (claimed.length > 0) return { kind: 'run', takeover: false }

  const held = s.maybe(
    apiIdempotency,
    await db
      .select()
      .from(apiIdempotency)
      .where(
        and(
          eq(apiIdempotency.tokenId, req.tokenId),
          eq(apiIdempotency.key, req.key),
        ),
      )
      .get(),
  )
  // Gone between the two: the first gave it up (it failed). Try again.
  if (!held) return { kind: 'busy' }
  if (held.request !== req.request || held.bodyHash !== req.bodyHash)
    return { kind: 'mismatch' }
  if (held.status === 'done')
    return {
      kind: 'replay',
      status: held.responseStatus ?? 200,
      body: held.responseBody ?? '',
    }
  if (now.getTime() - Date.parse(held.createdAt) < PENDING_STALE_MS)
    return { kind: 'busy' }
  // The first request's Worker went away mid-run, or it handed the key
  // back (releaseKey): take the claim over, once.
  const taken = await db
    .update(apiIdempotency)
    .set({ createdAt: now.toISOString() })
    .where(
      and(
        eq(apiIdempotency.tokenId, req.tokenId),
        eq(apiIdempotency.key, req.key),
        eq(apiIdempotency.status, 'pending'),
        eq(apiIdempotency.createdAt, held.createdAt),
      ),
    )
    .returning({ key: apiIdempotency.key })
  return taken.length > 0 ? { kind: 'run', takeover: true } : { kind: 'busy' }
}

/** Keep the answer, to replay to a retry. */
export async function keepAnswer(
  db: Database,
  {
    tokenId,
    key,
    viewerId,
  }: Pick<IdempotentRequest, 'tokenId' | 'key' | 'viewerId'>,
  status: number,
  body: string,
): Promise<void> {
  const s = await sealer(db, viewerId)
  await db
    .update(apiIdempotency)
    .set(
      s.set(
        apiIdempotency,
        { tokenId, key, viewerId },
        { status: 'done', responseStatus: status, responseBody: body },
      ),
    )
    .where(
      and(eq(apiIdempotency.tokenId, tokenId), eq(apiIdempotency.key, key)),
    )
}

/**
 * Hand the key back (our own failure, or an upstream that didn't answer):
 * the claim is left as if its Worker had gone, so a retry with the key
 * takes it over at once, and is told the action's record if it has one.
 */
export async function releaseKey(
  db: Database,
  tokenId: string,
  key: string,
  now = new Date(),
): Promise<void> {
  await db
    .update(apiIdempotency)
    .set({
      createdAt: new Date(now.getTime() - PENDING_STALE_MS).toISOString(),
    })
    .where(
      and(
        eq(apiIdempotency.tokenId, tokenId),
        eq(apiIdempotency.key, key),
        eq(apiIdempotency.status, 'pending'),
      ),
    )
}
