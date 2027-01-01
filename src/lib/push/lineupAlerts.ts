/**
 * Lineup guard's Alerts (docs/adr/0019): after a Viewer's leagues are read,
 * tell them of a Starter who's out while there's time to replace them. What
 * to say is fantasy/guard.ts; what's been said is kept with the league, so a
 * thing is said once. Run by their ViewerSync, and nothing else, so two
 * never send at once. Server only.
 */

import { and, eq, gte, inArray, or } from 'drizzle-orm'
import { alertLevels } from './deliver'
import { PushFailures, pushService } from './failures'
import { alertSenders, forgetDevices, sendAlert } from './send'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { OpsEnv } from '@/lib/ops/errors'
import { safeMessage } from '@/lib/ops/redact'
import { dbFromD1 } from '@/lib/db'
import {
  fantasyLeagues,
  lineupAlertSwitch,
  lineupChanges,
  lineupGuards,
  pushSubscriptions,
} from '@/lib/db/schema'
import { guardAlert } from '@/lib/fantasy/guard'
import { EVERYONE } from '@/lib/liveCard/switch'
import { sealer } from '@/lib/sealed/keys'

/** A change with no answer is settled, or given up on, well within this. */
const UNSETTLED_FOR_MS = 10 * 60_000

/**
 * Whether these Alerts are on, and for whom: rows in `lineup_alert_switch`,
 * so stopping them needs no deploy. No row, or a table that can't be read,
 * is off. What's shown in the app goes on.
 */
async function alertsOn(db: Database, viewerId: string): Promise<boolean> {
  try {
    const row = await db
      .select()
      .from(lineupAlertSwitch)
      .where(inArray(lineupAlertSwitch.viewerId, [EVERYONE, viewerId]))
      .limit(1)
      .get()
    return row !== undefined
  } catch (error) {
    console.warn('[lineup-alerts] switch unreadable: off', safeMessage(error))
    return false
  }
}

/**
 * After one provider's leagues are read, which each have their own pass.
 * `since`: when it began; what an earlier one read isn't news.
 */
export async function sendLineupAlerts(
  env: OpsEnv,
  viewerId: string,
  provider: 'espn' | 'sleeper',
  since: number,
): Promise<number> {
  const senders = alertSenders(env as CloudflareEnv)
  if (!senders) return 0
  const db = dbFromD1(env.DB)
  const s = await sealer(db, viewerId)
  const kept = await db
    .select({
      league: { id: fantasyLeagues.id, name: fantasyLeagues.name },
      guard: lineupGuards,
    })
    .from(lineupGuards)
    .innerJoin(fantasyLeagues, eq(fantasyLeagues.id, lineupGuards.leagueRowId))
    .where(
      and(
        eq(fantasyLeagues.viewerId, viewerId),
        eq(fantasyLeagues.provider, provider),
        eq(fantasyLeagues.enabled, true),
      ),
    )
  const fresh = kept
    .map(({ league, guard }) => {
      const { read, told } = s.open(lineupGuards, guard)
      return { ...s.open(fantasyLeagues, league), read, told }
    })
    .filter((r) => Date.parse(r.read.asOf) >= since && (r.read.guard || r.told))
  if (fresh.length === 0 || !(await alertsOn(db, viewerId))) return 0
  const level = (await alertLevels(db, [viewerId])).get(viewerId)
  if (level?.fantasy === 'off') return 0
  const devices = await db
    .select()
    .from(pushSubscriptions)
    .where(eq(pushSubscriptions.viewerId, viewerId))
  if (devices.length === 0) return 0
  const several =
    (
      await db
        .select({ id: fantasyLeagues.id })
        .from(fantasyLeagues)
        .where(
          and(
            eq(fantasyLeagues.viewerId, viewerId),
            eq(fantasyLeagues.enabled, true),
          ),
        )
        .limit(2)
    ).length > 1

  let sent = 0
  const failures = new PushFailures()
  const gone = new Set<string>()
  for (const r of fresh) {
    const alert = guardAlert({
      leagueRowId: r.id,
      leagueName: several ? r.name : null,
      read: r.read,
      told: r.told ?? null,
      now: Date.now(),
    })
    if (!alert) continue
    // They're setting it now, or did since ESPN was read: the next pass
    // knows how that came out.
    const changing = await db
      .select({ id: lineupChanges.id })
      .from(lineupChanges)
      .where(
        and(
          s.is(lineupChanges.leagueRowId, r.id),
          or(
            // One ESPN never answered for isn't waited on for good.
            and(
              inArray(lineupChanges.status, ['sending', 'unknown']),
              gte(
                lineupChanges.createdAt,
                new Date(Date.now() - UNSETTLED_FOR_MS).toISOString(),
              ),
            ),
            gte(lineupChanges.updatedAt, r.read.asOf),
          ),
        ),
      )
      .limit(1)
      .get()
    if (changing) continue
    let took = false
    for (const d of devices) {
      const message = alert.message(d.timeZone)
      const result = await sendAlert(d, message, senders, {
        topic: message.tag,
        ttlSeconds: alert.ttlSeconds,
        onFailed: failures.note,
      }).catch(() => {
        failures.noteThrown(pushService(d.endpoint))
        return 'failed' as const
      })
      if (result === 'sent') {
        sent++
        took = true
      }
      if (result === 'gone') gone.add(d.endpoint)
    }
    // One no device took is tried again next pass.
    if (took)
      await db
        .update(lineupGuards)
        .set(s.set(lineupGuards, { leagueRowId: r.id }, { told: alert.told }))
        .where(s.is(lineupGuards.leagueRowId, r.id))
  }
  await failures.report(env, 'lineup-alerts', { viewerId })
  await forgetDevices(db, gone)
  return sent
}
