/**
 * The Viewer's decision on an Agent's proposal (docs/adr/0008), from the
 * Agents page or a Mac app (docs/adr/0013, "Actions from native"): the same
 * plain functions behind both. Server only.
 */

import { z } from 'zod'
import { and, eq, ne } from 'drizzle-orm'
import { approveTrade, closeTrade } from './trading'
import type { TradeProposal } from './proposal'
import type { Device } from './tokens'
import type { CloudflareEnv, Database } from '@/lib/db'
import { tradeProposals } from '@/lib/db/schema'
import { startViewerSync } from '@/lib/live/startViewerSync'
import { sealer } from '@/lib/sealed/keys'

export const proposalIdInput = z.object({ id: z.string().min(1).max(64) })

/**
 * The Viewer approves an Agent's proposal, from the web or a Mac app:
 * approveTrade, and their sync looks the order up if Kalshi's reply was
 * lost.
 */
export async function approveProposal(
  env: CloudflareEnv,
  db: Database,
  viewerId: string,
  id: string,
  device: Device | null = null,
): Promise<TradeProposal> {
  const trade = await approveTrade(env, db, viewerId, id, new Date(), device)
  if (trade.status === 'unknown') {
    await startViewerSync(env, viewerId).catch(() => undefined)
  }
  return trade
}

/** The Viewer rejects a proposal; null if it was no longer waiting. */
export function rejectProposal(
  db: Database,
  viewerId: string,
  id: string,
  device: Device | null = null,
): Promise<TradeProposal | null> {
  return closeTrade(db, viewerId, id, 'rejected', undefined, new Date(), device)
}

/**
 * A proposal once decided (no longer pending), as it stands; undefined
 * while it waits. An `/api/v1` retry tells the first request's outcome
 * from it.
 */
export async function decidedProposal(
  db: Database,
  viewerId: string,
  id: string,
): Promise<TradeProposal | undefined> {
  const s = await sealer(db, viewerId)
  return s.maybe(
    tradeProposals,
    await db
      .select()
      .from(tradeProposals)
      .where(
        and(
          eq(tradeProposals.id, id),
          eq(tradeProposals.viewerId, viewerId),
          ne(tradeProposals.status, 'pending'),
        ),
      )
      .get(),
  )
}
