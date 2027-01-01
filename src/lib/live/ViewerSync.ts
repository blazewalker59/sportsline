/// <reference types="@cloudflare/workers-types" />
/**
 * One Viewer's syncing, on their own alarm (docs/adr/0005): Kalshi prices
 * and Prediction Alerts each minute while they hold open Predictions,
 * Kalshi positions every five minutes, ESPN and Sleeper Matchups every
 * two (thirty seconds while a Game is live in a League the Viewer's
 * Fantasy leagues play in), as are Agents' orders whose outcome isn't
 * known yet (0008). Each task keeps its own due time and backs off on its
 * own when it fails, so one Viewer's slow Source never delays another's.
 * With no connected accounts the object stops scheduling itself; it's
 * started when a Viewer connects or opens the app, and the Scheduler's
 * sweep restarts any that should be running.
 */

import { DurableObject } from 'cloudflare:workers'
import { and, eq, inArray } from 'drizzle-orm'
import { SYNC_TASKS } from './startViewerSync'
import type { CloudflareEnv } from '@/lib/db'
import type { SyncTask } from './startViewerSync'
import type { Allowance, RateWindow, Refresh } from '@/lib/agents/rateLimit'
import { dbFromD1 } from '@/lib/db'
import {
  cashOuts,
  espnAccounts,
  fantasyLeagues,
  gameIsLive,
  games,
  jobRuns,
  kalshiAccounts,
  predictions,
  sleeperAccounts,
  tradeProposals,
  user,
} from '@/lib/db/schema'
import { UNSETTLED } from '@/lib/agents/proposal'
import { reconcileTrades } from '@/lib/agents/reconcile'
import { REFRESHES_PER_MINUTE, hit, hitAllowance } from '@/lib/agents/rateLimit'
import { syncBigNights } from '@/lib/fantasy/bigNightSync'
import { syncAccount as syncSleeper } from '@/lib/fantasy/sleeper/sync'
import { syncAccount as syncEspn } from '@/lib/fantasy/sync'
import { SPORTS } from '@/lib/fantasy/sports'
import { refreshPrices, syncAccount as syncKalshi } from '@/lib/kalshi/sync'
import { UNSETTLED_CASH_OUTS, reconcileCashOuts } from '@/lib/kalshi/cashOutRun'
import { reportError } from '@/lib/ops/errors'
import { runJob } from '@/lib/ops/jobs'
import { sendLineupAlerts } from '@/lib/push/lineupAlerts'
import { sendPredictionAlerts } from '@/lib/push/predictionAlerts'
import { registerSealing } from '@/lib/sealed/keys'
import { moveIfDue } from '@/lib/sealed/rollout'

const MINUTE = 60_000
/** A failing task waits this long at most before trying again. */
const MAX_BACKOFF_MS = 30 * MINUTE

type Task = SyncTask

const EVERY: Record<Task, number> = {
  kalshiPrices: MINUTE,
  kalshiPositions: 5 * MINUTE,
  espn: 2 * MINUTE,
  sleeper: 2 * MINUTE,
  trades: 2 * MINUTE,
}

/** Matchups move with every play: read them this often while it's live. */
const WHILE_LIVE: Partial<Record<Task, number>> = {
  espn: 30_000,
  sleeper: 30_000,
}

interface TaskState {
  dueAt: number
  failures: number
}

/** What the Viewer has connected: the tasks worth running. */
interface Connected {
  /** They still have an account. */
  known: boolean
  kalshi: boolean
  openPredictions: boolean
  espn: boolean
  sleeper: boolean
  unsettledTrades: boolean
  /** A Game is live in a League one of their Fantasy leagues plays in. */
  fantasyLive: boolean
}

export class ViewerSync extends DurableObject<CloudflareEnv> {
  constructor(ctx: DurableObjectState, env: CloudflareEnv) {
    super(ctx, env)
    registerSealing(env)
  }

  /** This Viewer's API tokens' request counts (rateLimit.ts). */
  private rates = new Map<string, RateWindow>()
  /** Their account was deleted: nothing runs or is kept again. */
  private forgotten = false

  /** Count a request by a token: 0, or the seconds to wait. */
  hitRate(tokenId: string, allowance: Allowance = 'agent'): number {
    return hitAllowance(this.rates, tokenId, allowance, Date.now())
  }

  /**
   * Count a refresh the Viewer asked for (./refreshNow): 0, or the seconds
   * to wait. Stored, not only in memory: between two pulls to refresh this
   * object may well be evicted.
   *
   * The one after a cash out (`saleId`, checked by the caller) counts by
   * that sale instead: the Viewer's own refreshes never hold it back.
   */
  async hitRefresh(what: Refresh, saleId?: string): Promise<number> {
    if (saleId !== undefined) return this.hitSale(saleId)
    const key = `refresh:${what}`
    const kept = await this.ctx.storage.get<RateWindow>(key)
    const windows = new Map(kept ? [[key, kept]] : [])
    const wait = hit(windows, key, Date.now(), REFRESHES_PER_MINUTE)
    if (wait === 0) await this.ctx.storage.put(key, windows.get(key))
    return wait
  }

  private async hitSale(saleId: string): Promise<number> {
    const now = Date.now()
    const kept =
      await this.ctx.storage.get<Array<[string, RateWindow]>>('refresh:sales')
    const windows = new Map(
      (kept ?? []).filter(([, w]) => now - w.start < MINUTE),
    )
    const wait = hit(windows, saleId, now, REFRESHES_PER_MINUTE)
    if (wait === 0) await this.ctx.storage.put('refresh:sales', [...windows])
    return wait
  }

  /** Start (or keep) this Viewer's loop. Idempotent and cheap. */
  async start(viewerId: string): Promise<void> {
    if (this.forgotten) return
    if ((await this.ctx.storage.get<string>('viewerId')) !== viewerId)
      await this.ctx.storage.put('viewerId', viewerId)
    if ((await this.ctx.storage.getAlarm()) === null)
      await this.ctx.storage.setAlarm(Date.now())
  }

  /** Run every task now (a Viewer connected an account or synced). */
  async syncNow(viewerId: string): Promise<void> {
    if (this.forgotten) return
    await this.ctx.storage.put('viewerId', viewerId)
    await this.ctx.storage.delete('tasks')
    await this.ctx.storage.setAlarm(Date.now())
  }

  /**
   * Their account was deleted (docs/adr/0024): stop, and keep nothing. A
   * sync under way finds nowhere to write, and clears up after itself.
   */
  async forget(viewerId: string): Promise<void> {
    this.forgotten = true
    this.rates.clear()
    await this.ctx.storage.deleteAlarm()
    await this.ctx.storage.deleteAll()
    await dbFromD1(this.env.DB)
      .delete(jobRuns)
      .where(
        inArray(
          jobRuns.name,
          SYNC_TASKS.map((t) => `${t}:${viewerId}`),
        ),
      )
  }

  async alarm(): Promise<void> {
    const viewerId = await this.ctx.storage.get<string>('viewerId')
    if (!viewerId) return
    const connected = await this.connected(viewerId)
    if (!connected.known) return this.forget(viewerId)
    // Before anything of theirs is read or written here.
    await moveIfDue(this.env, viewerId).catch((error: unknown) =>
      reportError(this.env, 'sealing', error),
    )
    const wanted: Array<Task> = [
      ...(connected.kalshi && connected.openPredictions
        ? (['kalshiPrices'] as const)
        : []),
      ...(connected.kalshi ? (['kalshiPositions'] as const) : []),
      ...(connected.espn ? (['espn'] as const) : []),
      ...(connected.sleeper ? (['sleeper'] as const) : []),
      ...(connected.unsettledTrades ? (['trades'] as const) : []),
    ]
    const tasks =
      (await this.ctx.storage.get<Partial<Record<Task, TaskState>>>('tasks')) ??
      {}
    // A task that's paused (no open Predictions, an account disconnected)
    // leaves the health page, so it isn't reported as stale while idle.
    // Cleared once each time the set of paused tasks changes.
    const paused = (Object.keys(EVERY) as Array<Task>).filter(
      (t) => !wanted.includes(t),
    )
    if ((await this.ctx.storage.get<string>('paused')) !== paused.join()) {
      if (paused.length > 0)
        await dbFromD1(this.env.DB)
          .delete(jobRuns)
          .where(
            inArray(
              jobRuns.name,
              paused.map((t) => `${t}:${viewerId}`),
            ),
          )
      for (const t of paused) delete tasks[t]
      await this.ctx.storage.put('tasks', tasks)
      await this.ctx.storage.put('paused', paused.join())
    }
    // Nothing connected (or everything disconnected): stop until started.
    if (wanted.length === 0) return

    // A Game going live mid-wait is picked up at the next due time.
    const every = (t: Task) =>
      (connected.fantasyLive ? WHILE_LIVE[t] : undefined) ?? EVERY[t]
    const now = Date.now()
    for (const task of wanted) {
      const state = tasks[task] ?? { dueAt: 0, failures: 0 }
      if (state.dueAt > now) continue
      const ok = await this.run(task, viewerId)
      if (this.isForgotten()) return this.forget(viewerId)
      const failures = ok ? 0 : state.failures + 1
      const wait = ok
        ? every(task)
        : Math.min(MAX_BACKOFF_MS, EVERY[task] * 2 ** failures)
      tasks[task] = { dueAt: Date.now() + wait, failures }
    }
    await this.ctx.storage.put('tasks', tasks)
    const next = Math.min(
      ...wanted.map((t) => tasks[t]?.dueAt ?? now + every(t)),
      // Holding no open Predictions: look again for new ones in five minutes.
      now + 5 * MINUTE,
    )
    await this.ctx.storage.setAlarm(Math.max(next, Date.now() + 5_000))
  }

  private async run(task: Task, viewerId: string): Promise<boolean> {
    const env = this.env
    const job = (work: () => Promise<unknown>) =>
      runJob(
        env,
        `${task}:${viewerId}`,
        EVERY[task],
        () =>
          work().catch((error: unknown) => {
            // Cut short by their account being deleted: not a failure.
            if (!this.forgotten) throw error
          }),
        { viewerId },
      ).then((r) => r.ok)
    switch (task) {
      case 'kalshiPrices':
        // Odds first, then any Prediction Alerts they reveal. Without new
        // odds a result may still be news; then the job fails, and waits
        // longer before asking Kalshi again.
        return job(async () => {
          try {
            await refreshPrices(env, viewerId)
          } finally {
            await sendPredictionAlerts(env, viewerId)
          }
        })
      case 'kalshiPositions':
        return job(() => syncKalshi(env, viewerId))
      case 'espn':
        // The leagues first, then anyone in a Lineup who's out, then who's
        // having a Big night: its failure isn't the sync's.
        return job(async () => {
          const since = Date.now()
          await syncEspn(env, viewerId)
          await sendLineupAlerts(env, viewerId, 'espn', since)
          await syncBigNights(env, viewerId).catch((error: unknown) =>
            reportError(env, 'espn', error, { viewerId, step: 'big-night' }),
          )
        })
      case 'sleeper':
        return job(async () => {
          const since = Date.now()
          await syncSleeper(env, viewerId)
          await sendLineupAlerts(env, viewerId, 'sleeper', since)
        })
      case 'trades':
        // Agents' approved orders and the Viewer's own cash outs.
        return job(async () => {
          await reconcileTrades(env, viewerId)
          await reconcileCashOuts(env, viewerId)
        })
    }
  }

  /** Asked again after a wait, when `forget` may have run. */
  private isForgotten(): boolean {
    return this.forgotten
  }

  private async connected(viewerId: string): Promise<Connected> {
    const db = dbFromD1(this.env.DB)
    const [
      account,
      kalshi,
      open,
      espn,
      sleeper,
      unsettled,
      cashingOut,
      sports,
    ] = await Promise.all([
      db.select({ id: user.id }).from(user).where(eq(user.id, viewerId)).get(),
      db
        .select({ id: kalshiAccounts.viewerId })
        .from(kalshiAccounts)
        .where(eq(kalshiAccounts.viewerId, viewerId))
        .get(),
      db
        .select({ id: predictions.id })
        .from(predictions)
        .where(
          and(
            eq(predictions.viewerId, viewerId),
            eq(predictions.status, 'open'),
          ),
        )
        .limit(1)
        .get(),
      db
        .select({ id: espnAccounts.viewerId })
        .from(espnAccounts)
        .where(eq(espnAccounts.viewerId, viewerId))
        .get(),
      db
        .select({ id: sleeperAccounts.viewerId })
        .from(sleeperAccounts)
        .where(eq(sleeperAccounts.viewerId, viewerId))
        .get(),
      db
        .select({ id: tradeProposals.id })
        .from(tradeProposals)
        .where(
          and(
            eq(tradeProposals.viewerId, viewerId),
            inArray(tradeProposals.status, UNSETTLED),
          ),
        )
        .limit(1)
        .get(),
      db
        .select({ id: cashOuts.id })
        .from(cashOuts)
        .where(
          and(
            eq(cashOuts.viewerId, viewerId),
            inArray(cashOuts.status, UNSETTLED_CASH_OUTS),
          ),
        )
        .limit(1)
        .get(),
      db
        .selectDistinct({ sport: fantasyLeagues.sport })
        .from(fantasyLeagues)
        .where(
          and(
            eq(fantasyLeagues.viewerId, viewerId),
            eq(fantasyLeagues.enabled, true),
          ),
        ),
    ])
    const leagues = [...new Set(sports.map((s) => SPORTS[s.sport].league))]
    const live =
      leagues.length > 0 &&
      (await db
        .select({ id: games.id })
        .from(games)
        .where(and(inArray(games.league, leagues), gameIsLive))
        .limit(1)
        .get())
    return {
      known: Boolean(account),
      kalshi: Boolean(kalshi),
      openPredictions: Boolean(open),
      espn: Boolean(espn),
      sleeper: Boolean(sleeper),
      unsettledTrades: Boolean(unsettled) || Boolean(cashingOut),
      fantasyLive: Boolean(live),
    }
  }
}
