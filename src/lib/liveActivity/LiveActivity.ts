/// <reference types="@cloudflare/workers-types" />
/**
 * One Viewer's Live Activity on their iPhone, through Hark (docs/adr/0014).
 * The single writer of that one card: it holds the activity's id, what the
 * card last said, the focus and every pacing timestamp, so no two requests
 * race and nothing is started twice.
 *
 * It steps the engine (./engine) when:
 *  - a LiveGame it watches reports a change (score, clock, a Play), at most
 *    one step per signal, the engine pacing the actual sends;
 *  - its alarm fires: each minute while something is live or a card is up
 *    (re-reading Stakes and the focus), every five otherwise, or when the
 *    engine asked to be woken (a coalesced update, a backoff ending);
 *  - the owner changes settings or asks for a test.
 * With the mode off and no card up, it stops scheduling itself; settings
 * and the Scheduler's sweep start it again.
 */

import { DurableObject } from 'cloudflare:workers'
import { eq } from 'drizzle-orm'
import { EMPTY_FACTS, applySignal, buildCandidates } from './candidates'
import { INITIAL_STATE, sendTest, step } from './engine'
import { harkClient, redact } from './hark'
import { readFacts, readRecentPlays } from './inputs'
import { harkWebhookFor, readSettings } from './settings'
import { PLAY_FRESH_MS } from './format'
import { NO_DEVICE_REPORT_AFTER, QUICK_END_REPORT_AFTER } from './pacing'
import type { Facts, GameSignal } from './candidates'
import type { ActivityState, LogEvent } from './engine'
import type { HarkClient } from './hark'
import type { PlayLine } from './format'
import type { CloudflareEnv } from '@/lib/db'
import type { ViewerProfile } from '@/lib/viewer/session'
import { dbFromD1 } from '@/lib/db'
import { user } from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'

const STATE_KEY = 'state'
const VIEWER_KEY = 'viewerId'
const WATCHING_KEY = 'watching'
const MINUTE = 60_000
/** Re-read Stakes and Games this often while stepping on signals. */
const FACTS_TTL_MS = 55_000
/** A LiveGame keeps signalling us this long after we last asked. */
export const WATCH_TTL_MS = 3 * MINUTE
/** Failures in a row before the admins hear about it. */
const REPORT_AFTER_FAILURES = 3

export interface LiveActivityStatus {
  message: string
  showing: string | null
  focus: string | null
  lastError: { at: string; message: string } | null
  lastSentAt: string | null
}

export class LiveActivity extends DurableObject<CloudflareEnv> {
  private facts: Facts = EMPTY_FACTS
  private plays: Record<string, PlayLine> = {}
  private running: Promise<unknown> = Promise.resolve()

  /** Settings changed: step now, and a start may take the phone's slot. */
  async configure(viewerId: string): Promise<void> {
    await this.ctx.storage.put(VIEWER_KEY, viewerId)
    const state = await this.state()
    await this.ctx.storage.put(STATE_KEY, {
      ...state,
      deliberate: true,
      backoffUntil: 0,
    })
    this.facts = EMPTY_FACTS
    await this.ctx.storage.setAlarm(Date.now())
  }

  /** Keep the loop running (the Scheduler's sweep). Idempotent. */
  async ensure(viewerId: string): Promise<void> {
    if ((await this.ctx.storage.get<string>(VIEWER_KEY)) !== viewerId)
      await this.ctx.storage.put(VIEWER_KEY, viewerId)
    if ((await this.ctx.storage.getAlarm()) === null)
      await this.ctx.storage.setAlarm(Date.now())
  }

  /** A watched LiveGame's poll changed something (LiveGame.apply). */
  async onGame(signal: GameSignal): Promise<void> {
    if (signal.play) this.plays[signal.gameId] = signal.play
    this.facts = applySignal(this.facts, signal)
    await this.exclusive(() => this.tick())
  }

  async sendTest(): Promise<{
    sent: boolean
    retryInSeconds: number | null
    message: string
  }> {
    return this.exclusive(async () => {
      const ready = await this.ready()
      if (!ready)
        return {
          sent: false,
          retryInSeconds: null,
          message: 'No Hark webhook is set up',
        }
      const settings = await readSettings(ready.db, ready.viewer.id)
      const now = Date.now()
      const result = await sendTest(await this.state(), settings.style, {
        viewerId: ready.viewer.id,
        client: ready.client,
        now,
      })
      await this.save(
        ready.viewer.id,
        await this.state(),
        result.state,
        result.log,
      )
      if (result.wakeAt !== null) await this.wakeBy(result.wakeAt)
      return {
        sent: result.sent,
        retryInSeconds: result.retryInSeconds,
        message: result.sent
          ? result.state.status
          : result.retryInSeconds !== null
            ? `Try again in ${result.retryInSeconds}s`
            : result.state.status,
      }
    })
  }

  async status(): Promise<LiveActivityStatus> {
    const s = await this.state()
    const iso = (t: number) => (t > 0 ? new Date(t).toISOString() : null)
    return {
      message: s.status,
      showing: s.activity ? (s.sent?.title ?? null) : null,
      focus: s.focus?.key ?? null,
      lastError: s.lastError
        ? {
            at: new Date(s.lastError.at).toISOString(),
            message: s.lastError.message,
          }
        : null,
      lastSentAt: iso(s.lastSentAt),
    }
  }

  async alarm(): Promise<void> {
    await this.exclusive(() => this.tick({ fresh: true }))
  }

  // ── Internals ────────────────────────────────────────────────────────

  /** One step at a time: a Hark request awaits, and input gates don't hold. */
  private exclusive<T>(run: () => Promise<T>): Promise<T> {
    const next = this.running.then(run)
    this.running = next.catch(() => undefined)
    return next
  }

  private async state(): Promise<ActivityState> {
    return {
      ...INITIAL_STATE,
      ...((await this.ctx.storage.get<ActivityState>(STATE_KEY)) ?? {}),
    }
  }

  /** The owner and their client, or null (no webhook: nothing runs). */
  private async ready(): Promise<{
    db: ReturnType<typeof dbFromD1>
    viewer: ViewerProfile
    client: HarkClient
  } | null> {
    const viewerId = await this.ctx.storage.get<string>(VIEWER_KEY)
    if (!viewerId) return null
    const db = dbFromD1(this.env.DB)
    const row = await db
      .select({
        id: user.id,
        name: user.name,
        email: user.email,
        image: user.image,
      })
      .from(user)
      .where(eq(user.id, viewerId))
      .get()
    if (!row) return null
    const viewer: ViewerProfile = { ...row, image: row.image ?? null }
    const webhook = harkWebhookFor(this.env, viewer)
    if (!webhook) return null
    return { db, viewer, client: harkClient(webhook) }
  }

  private async tick({
    fresh = false,
  }: { fresh?: boolean } = {}): Promise<void> {
    const ready = await this.ready()
    const before = await this.state()
    if (!ready) {
      if (before.status !== 'Not available') {
        await this.ctx.storage.put(STATE_KEY, {
          ...before,
          status: 'Not available',
        })
        console.log('[live-activity]', JSON.stringify({ event: 'unavailable' }))
      }
      return
    }
    const { db, viewer, client } = ready
    const settings = await readSettings(db, viewer.id)
    const now = Date.now()
    if (settings.mode === 'off' && !before.activity) {
      if (before.status !== 'Off')
        await this.ctx.storage.put(STATE_KEY, {
          ...before,
          focus: null,
          status: 'Off',
        })
      await this.watch([])
      return
    }

    for (const [id, p] of Object.entries(this.plays))
      if (now - p.at > PLAY_FRESH_MS) delete this.plays[id]
    if (
      settings.mode !== 'off' &&
      (fresh || now - this.facts.at > FACTS_TTL_MS)
    ) {
      const extra = [
        before.focus?.key.startsWith('game:')
          ? before.focus.key.slice(5)
          : null,
        settings.mode === 'game' ? settings.pinnedGameId : null,
      ].filter((id): id is string => Boolean(id))
      const fantasy =
        settings.mode === 'fantasy' ||
        Boolean(before.focus?.key.startsWith('fantasy:'))
      this.facts = await readFacts(
        db,
        viewer,
        now,
        [...new Set(extra)],
        fantasy,
      )
      const quiet = this.facts.games
        .map((g) => g.facts.id)
        .filter((id) => !this.plays[id])
      Object.assign(this.plays, await readRecentPlays(db, quiet, now))
    }
    const facts = settings.mode === 'off' ? EMPTY_FACTS : this.facts
    const candidates = buildCandidates(
      facts,
      this.plays,
      settings,
      before.focus?.key ?? null,
      now,
    )
    const result = await step(before, settings, candidates, {
      viewerId: viewer.id,
      client,
      now,
    })
    await this.save(viewer.id, before, result.state, result.log)

    // Watch the live Games that could take the focus, for prompt signals.
    await this.watch(
      candidates
        .filter((c) => c.key.startsWith('game:'))
        .map((c) => c.key.slice(5)),
    )
    const anyLive = candidates.length > 0 || result.state.activity !== null
    const idleAt =
      settings.mode === 'off' && !result.state.activity
        ? null
        : now + (anyLive ? MINUTE : 5 * MINUTE)
    const wakeAt = [result.wakeAt, idleAt]
      .filter((t): t is number => t !== null)
      .reduce((a, b) => Math.min(a, b), Infinity)
    if (Number.isFinite(wakeAt))
      await this.wakeBy(Math.max(wakeAt, now + 1_000), fresh)
  }

  /** Set the alarm no later than `at` (on an alarm, replace it outright). */
  private async wakeBy(at: number, replace = false): Promise<void> {
    const current = await this.ctx.storage.getAlarm()
    if (replace || current === null || current > at)
      await this.ctx.storage.setAlarm(at)
  }

  private async save(
    viewerId: string,
    before: ActivityState,
    after: ActivityState,
    log: ReadonlyArray<LogEvent>,
  ): Promise<void> {
    await this.ctx.storage.put(STATE_KEY, after)
    for (const event of log)
      console.log('[live-activity]', redact(JSON.stringify(event)))
    const crossed =
      before.failures < REPORT_AFTER_FAILURES &&
      after.failures >= REPORT_AFTER_FAILURES
    const webhookGone =
      after.lastError?.message.includes('Unknown webhook') &&
      before.lastError?.message !== after.lastError.message
    // iOS dropping a start (updates never delivered) is reported each
    // time; the admins are pushed only once restarting hasn't helped.
    const dropped = after.drops > before.drops
    if (dropped && after.lastError && !crossed && !webhookGone)
      await reportError(
        this.env,
        'live-activity-undelivered',
        new Error(redact(after.lastError.message)),
        { viewerId, drops: after.drops },
        { notify: after.drops > 2 },
      )
    // Starts no iPhone takes, or cards ending right after their start, are
    // retried with backoff (engine.ts, terminal); reported once a run, as
    // they cross their threshold.
    if (
      before.noDevice < NO_DEVICE_REPORT_AFTER &&
      after.noDevice >= NO_DEVICE_REPORT_AFTER
    )
      await reportError(
        this.env,
        'live-activity',
        new Error(
          `start: no iPhone took the last ${after.noDevice} starts (accepted 0); retrying every few minutes`,
        ),
        { viewerId, noDevice: after.noDevice },
      )
    if (
      before.quickEnds < QUICK_END_REPORT_AFTER &&
      after.quickEnds >= QUICK_END_REPORT_AFTER
    )
      await reportError(
        this.env,
        'live-activity',
        new Error(
          `update: the last ${after.quickEnds} cards ended (409) before an update reached them; backing off between starts`,
        ),
        { viewerId, quickEnds: after.quickEnds },
      )
    if ((crossed || webhookGone) && after.lastError)
      await reportError(
        this.env,
        'live-activity',
        new Error(redact(after.lastError.message)),
        {
          viewerId,
          failures: after.failures,
        },
      )
  }

  /** Ask these LiveGames to signal us; drop the ones no longer wanted. */
  private async watch(gameIds: ReadonlyArray<string>): Promise<void> {
    const viewerId = await this.ctx.storage.get<string>(VIEWER_KEY)
    if (!viewerId) return
    const before =
      (await this.ctx.storage.get<Record<string, number>>(WATCHING_KEY)) ?? {}
    const now = Date.now()
    const next: Record<string, number> = {}
    const calls: Array<Promise<unknown>> = []
    for (const id of gameIds) {
      // Renewed when half its time has gone.
      if ((before[id] ?? 0) - now > WATCH_TTL_MS / 2) next[id] = before[id]
      else {
        next[id] = now + WATCH_TTL_MS
        calls.push(this.liveGame(id).watchActivity(viewerId, next[id]))
      }
    }
    for (const id of Object.keys(before))
      if (!(id in next) && before[id] > now)
        calls.push(this.liveGame(id).watchActivity(viewerId, 0))
    const results = await Promise.allSettled(calls)
    for (const r of results)
      if (r.status === 'rejected')
        console.warn('[live-activity] watch failed', redact(String(r.reason)))
    await this.ctx.storage.put(WATCHING_KEY, next)
  }

  private liveGame(gameId: string) {
    return this.env.LIVE_GAME.get(this.env.LIVE_GAME.idFromName(gameId))
  }
}
