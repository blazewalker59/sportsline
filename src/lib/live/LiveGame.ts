/// <reference types="@cloudflare/workers-types" />
/**
 * One Durable Object per live Game (docs/adr/0001). It polls the Game's
 * Source on an alarm, diffs the reported items against what it has already
 * seen, persists new Plays, Revisions, Overturns and Removals to D1 (the only
 * store), and hands the resulting Timeline events to the LiveHub.
 */

import { DurableObject } from 'cloudflare:workers'
import { eq, getTableColumns, inArray, sql } from 'drizzle-orm'
import {
  diffItems,
  fingerprint,
  hash,
  involvedShare,
  keepInvolved,
} from './diff'
import { chunk, resolve } from './identity'
import {
  TRANSIENT_REPORT_AFTER,
  isRateLimited,
  isTransient,
  nextPollDelay,
  retryAfterFailure,
} from './pacing'
import { apiSituation, itemRow, storedSituation, toTimelineItem } from './rows'
import type { BatchItem } from 'drizzle-orm/batch'
import type { SeenItem } from './diff'
import type { ItemRow, TrackedGame } from './rows'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { TimelineEvent, TimelineItem } from '@/lib/model/timeline'
import type {
  GameBox,
  GameSnapshot,
  Pause,
  SourceBox,
  SourceItem,
} from '@/lib/model/types'
import type { GameSignal } from '@/lib/liveActivity/candidates'
import { sourceFor } from '@/lib/sources'
import { isCollege } from '@/lib/model/types'
import {
  games,
  itemPlayers,
  players,
  timelineChanges,
  timelineItems,
} from '@/lib/db/schema'
import { teamColors } from '@/lib/brand/teamColors'
import { dbFromD1 } from '@/lib/db'
import { isAlertCandidate } from '@/lib/push/alerts'
import { deliverAlerts, vapidKeys } from '@/lib/push/deliver'
import { PushFailures } from '@/lib/push/failures'
import { reportError } from '@/lib/ops/errors'
import { canonicalStart } from '@/lib/time/instant'

const GAME_KEY = 'game'
const SEEN_PREFIX = 'seen:'
const ERRORS_KEY = 'errors'
const POLLED_KEY = 'polled'
/** When the Source started answering 429, while it still is. */
const RATE_LIMITED_KEY = 'rateLimitedSince'
const ALERT_LOG_KEY = 'alertLog'
const ALERT_WINDOW_MS = 15 * 60_000
const ALERTS_PER_WINDOW = 6
/**
 * Give up after this many consecutive failed polls; the schedule sync
 * re-wakes live Games (track), each for one more try until a poll succeeds.
 */
const MAX_CONSECUTIVE_ERRORS = 20
/** What the games row was last written with (status, score, Situation, box). */
const GAME_HASH_KEY = 'gameHash'
/** Set once a full box score (not just the Plays') is stored. */
const FULL_BOX_KEY = 'fullBox'
/** Slow polls of a final Game while its box score is only the Plays'. */
const BOX_RETRIES_KEY = 'boxRetries'
export const BOX_RETRY_MS = 5 * 60_000
export const MAX_BOX_RETRIES = 12
/**
 * Set once a poll found the Game final and stopped polling it. The schedule
 * sync can still list the Game as live for a while after (its scoreboard
 * lags the Game's own feed); track() then leaves it be.
 */
const ENDED_KEY = 'ended'
/** When refresh() last polled; page views of a Game ask at most this often. */
const REFRESHED_KEY = 'refreshedAt'
export const REFRESH_EVERY_MS = 5 * 60_000
/**
 * Live Activities (docs/adr/0014) watching this Game: viewer id → until
 * when (ms). Each is signalled after a poll that changed what its card
 * shows; a watcher renews itself every few minutes, or lapses.
 */
const WATCHERS_KEY = 'activityWatchers'
/** Consecutive polls the Source answered with its fallback. */
const FALLBACKS_KEY = 'fallbacks'
/** Set once this Game's lossy fallback has pushed the admins. */
const LOSSY_PUSHED_KEY = 'lossyPushed'
/**
 * A fallback is only warned about until it lasts this many polls in a
 * row (minutes, live): then it's reported, and again each as many more.
 */
export const FALLBACK_REPORT_EVERY = 30
/**
 * A fallback naming players on fewer plays than this is losing them, and
 * pushes the admins; above it (the core API runs 85–96%) it's only logged.
 */
export const FALLBACK_LOSSY_BELOW = 0.75
// D1 caps bound parameters per statement at 100.
const ITEM_ROWS_PER_INSERT = 3
const PLAYER_ROWS_PER_INSERT = 45
/** Ids a statement matches with `inArray`, beside a few other values. */
const IDS_PER_STATEMENT = 90
/** Change-log rows per insert: 5 bound values each, under D1's 100. */
const CHANGE_ROWS_PER_INSERT = 19

export interface TrackRequest extends TrackedGame {
  awayTeam: TrackedGame['awayTeam'] & { name: string }
  homeTeam: TrackedGame['homeTeam'] & { name: string }
}

export function itemId(gameId: string, key: string): string {
  return `${gameId}~${key}`
}

export class LiveGame extends DurableObject<CloudflareEnv> {
  private seen: Map<string, SeenItem> | null = null
  /** Source → Sportsline player ids already resolved, so box scores don't re-query. */
  private knownPlayers = new Map<string, string>()
  /** The poll in progress, so the next waits its turn (see exclusive). */
  private polling: Promise<unknown> = Promise.resolve()
  /** What Live Activities were last told (status, score, clock). */
  private signalled: string | null = null

  /**
   * Start (or keep) tracking this Game. Idempotent; the schedule sync calls
   * it every minute. It deliberately leaves the error count alone: a Game
   * that gave up after MAX_CONSECUTIVE_ERRORS gets one try per wake, not
   * another full run of fast retries, until a poll succeeds and resets it.
   * `delayMs` puts off the first poll (staggering a past day's backfills);
   * an alarm already set is never moved. A Game already polled to its end
   * isn't polled again (ENDED_KEY).
   */
  async track(game: TrackRequest, delayMs = 0): Promise<void> {
    await this.ctx.storage.put(GAME_KEY, game)
    if (await this.ctx.storage.get<boolean>(ENDED_KEY)) return
    const alarm = await this.ctx.storage.getAlarm()
    if (alarm === null) await this.ctx.storage.setAlarm(Date.now() + delayMs)
  }

  /**
   * Poll the Source once more, outside the alarm loop: e.g. to fill in the
   * box score of a Game that finished before box scores were stored. True
   * when it polled; false if this LiveGame never tracked the Game, an alarm
   * is due to poll anyway, or it polled within REFRESH_EVERY_MS.
   */
  async refresh(): Promise<boolean> {
    return this.exclusive(async () => {
      const game = await this.ctx.storage.get<TrackRequest>(GAME_KEY)
      if (!game) return false
      if ((await this.ctx.storage.getAlarm()) !== null) return false
      const last = await this.ctx.storage.get<number>(REFRESHED_KEY)
      if (last !== undefined && Date.now() - last < REFRESH_EVERY_MS) {
        return false
      }
      // Stamped before the fetch, so a failing Source is throttled too.
      await this.ctx.storage.put(REFRESHED_KEY, Date.now())
      const snapshot = await sourceFor(game.league).snapshot(game.sourceGameId)
      await this.apply(game, snapshot)
      return true
    })
  }

  alarm(): Promise<void> {
    return this.exclusive(() => this.poll())
  }

  /**
   * A Live Activity asks to be told about this Game until `until` (ms);
   * 0 stops. Its next signal carries the latest state.
   */
  async watchActivity(viewerId: string, until: number): Promise<void> {
    const watchers =
      (await this.ctx.storage.get<Record<string, number>>(WATCHERS_KEY)) ?? {}
    const now = Date.now()
    for (const [id, t] of Object.entries(watchers))
      if (t <= now) delete watchers[id]
    if (until > now) watchers[viewerId] = until
    else delete watchers[viewerId]
    this.signalled = null
    await this.ctx.storage.put(WATCHERS_KEY, watchers)
  }

  /**
   * Run polls one at a time. Input gates don't hold across a Source fetch,
   * so a refresh() and the alarm could otherwise both diff against the same
   * `seen` and record, publish and Alert the same changes twice.
   */
  private exclusive<T>(run: () => Promise<T>): Promise<T> {
    const next = this.polling.then(run)
    this.polling = next.catch(() => undefined)
    return next
  }

  private async poll(): Promise<void> {
    const game = await this.ctx.storage.get<TrackRequest>(GAME_KEY)
    if (!game) return
    // Polled to its end already: a second alarm run, queued by a track()
    // during an earlier poll (getAlarm() is null while one runs), or a
    // retry alarm set before the end, must not poll it again (#103).
    if (await this.ctx.storage.get<boolean>(ENDED_KEY)) {
      await this.ctx.storage.deleteAlarm()
      return
    }
    let delay: number | null
    try {
      const snapshot = await sourceFor(game.league).snapshot(game.sourceGameId)
      const items = await this.apply(game, snapshot)
      await this.noteFallback(game, snapshot.fallback, items)
      await this.ctx.storage.put(ERRORS_KEY, 0)
      await this.ctx.storage.delete(RATE_LIMITED_KEY)
      delay =
        nextPollDelay(
          snapshot.status,
          snapshot.startsAt,
          new Date(),
          snapshot.pollHintSeconds,
          pauseOf(snapshot),
        ) ?? (await this.boxRetryDelay(snapshot))
      if (delay === null && snapshot.status === 'final') {
        await this.ctx.storage.put(ENDED_KEY, true)
        // Any alarm set meanwhile (a retry, a track() during this poll)
        // would only poll the ended Game again.
        await this.ctx.storage.deleteAlarm()
      }
    } catch (error) {
      const errors = ((await this.ctx.storage.get<number>(ERRORS_KEY)) ?? 0) + 1
      await this.ctx.storage.put(ERRORS_KEY, errors)
      let rateLimitedSince: number | null = null
      if (isRateLimited(error)) {
        rateLimitedSince =
          (await this.ctx.storage.get<number>(RATE_LIMITED_KEY)) ?? Date.now()
        await this.ctx.storage.put(RATE_LIMITED_KEY, rateLimitedSince)
      } else {
        await this.ctx.storage.delete(RATE_LIMITED_KEY)
      }
      const retry = retryAfterFailure(rateLimitedSince, Date.now())
      // A blip (a timeout, a 5xx) is retried quietly; one that lasts is
      // reported.
      if (
        retry.report &&
        (!isTransient(error) || errors >= TRANSIENT_REPORT_AFTER)
      ) {
        await reportError(this.env, 'live-game', error, {
          gameId: game.gameId,
          errors,
        })
      }
      delay = errors >= MAX_CONSECUTIVE_ERRORS ? null : retry.delayMs
    }
    if (delay !== null) await this.ctx.storage.setAlarm(Date.now() + delay)
  }

  /**
   * A Game that's over stops polling, unless its box score is still only
   * the Plays' (the Source's failed): then it checks back every
   * BOX_RETRY_MS, MAX_BOX_RETRIES times, for the full one.
   */
  private async boxRetryDelay(snapshot: GameSnapshot): Promise<number | null> {
    if (snapshot.status !== 'final' || !snapshot.boxPartial) {
      await this.ctx.storage.delete(BOX_RETRIES_KEY)
      return null
    }
    const retries =
      ((await this.ctx.storage.get<number>(BOX_RETRIES_KEY)) ?? 0) + 1
    await this.ctx.storage.put(BOX_RETRIES_KEY, retries)
    return retries > MAX_BOX_RETRIES ? null : BOX_RETRY_MS
  }

  /**
   * Count polls in a row on the Source's fallback; log one that lasts, and
   * push the admins only when it's losing who was Involved, once a Game.
   */
  private async noteFallback(
    game: TrackRequest,
    fallback: string | undefined,
    items: ReadonlyArray<SourceItem>,
  ): Promise<void> {
    if (!fallback) {
      await this.ctx.storage.delete(FALLBACKS_KEY)
      return
    }
    const fallbacks =
      ((await this.ctx.storage.get<number>(FALLBACKS_KEY)) ?? 0) + 1
    await this.ctx.storage.put(FALLBACKS_KEY, fallbacks)
    if (fallbacks % FALLBACK_REPORT_EVERY === 0) {
      const share = involvedShare(items)
      const lossy = share !== null && share < FALLBACK_LOSSY_BELOW
      // Pushed once a Game; later reports are only recorded.
      const pushed = Boolean(
        await this.ctx.storage.get<boolean>(LOSSY_PUSHED_KEY),
      )
      if (lossy && !pushed) await this.ctx.storage.put(LOSSY_PUSHED_KEY, true)
      await reportError(
        this.env,
        lossy ? 'source-fallback-lossy' : 'source-fallback',
        new Error(`${game.league}: ${fallback}`),
        {
          gameId: game.gameId,
          fallbacks,
          involvedShare: share === null ? null : Math.round(share * 100) / 100,
        },
        { notify: lossy && !pushed },
      )
    }
  }

  private async loadSeen(): Promise<Map<string, SeenItem>> {
    if (!this.seen) {
      const stored = await this.ctx.storage.list<SeenItem>({
        prefix: SEEN_PREFIX,
      })
      this.seen = new Map(
        [...stored].map(([k, v]) => [k.slice(SEEN_PREFIX.length), v]),
      )
    }
    return this.seen
  }

  /** Record a snapshot's changes; gives back its items as recorded. */
  private async apply(
    game: TrackRequest,
    snapshot: GameSnapshot,
  ): Promise<ReadonlyArray<SourceItem>> {
    const seen = await this.loadSeen()
    // On a fallback, keep the players a play was seen with before.
    const items = snapshot.fallback
      ? keepInvolved(seen, snapshot.items)
      : snapshot.items
    const changes = diffItems(seen, items)
    const db = dbFromD1(this.env.DB)
    const now = new Date().toISOString()

    const touched = changes.flatMap((c) =>
      c.type === 'removed' ? [] : [c.item],
    )
    const boxPlayers =
      snapshot.box?.tables.flatMap((t) => t.rows.map((r) => r.player)) ?? []
    const playerIds = await resolve(
      db,
      'player',
      sourceFor(game.league).source,
      game.league,
      [
        ...touched.flatMap((i) =>
          i.kind === 'play' ? [...i.involved, ...i.credits] : [],
        ),
        ...boxPlayers.filter((p) => !this.knownPlayers.has(p.sourceId)),
      ],
    )
    // College Leagues read few or no rosters (college basketball none):
    // a Player first met in a Game gets a row of their own here, with the
    // box score's team, so their page and Follows work. A roster's row is
    // never overwritten.
    if (isCollege(game.league)) {
      const teamOf = new Map<string, string>()
      for (const t of snapshot.box?.tables ?? [])
        for (const r of t.rows)
          teamOf.set(
            r.player.sourceId,
            t.side === 'away' ? game.awayTeam.id : game.homeTeam.id,
          )
      const named = new Map<string, string>()
      for (const p of [
        ...boxPlayers,
        ...touched.flatMap((i) =>
          i.kind === 'play' ? [...i.involved, ...i.credits] : [],
        ),
      ])
        if (!p.name.startsWith('#')) named.set(p.sourceId, p.name)
      const fresh = [...playerIds].filter(
        ([sourceId]) => !this.knownPlayers.has(sourceId) && named.has(sourceId),
      )
      // Five columns a row: 16 rows stay under D1's 100 bound parameters.
      for (const part of chunk(fresh, 16))
        await db
          .insert(players)
          .values(
            part.map(([sourceId, id]) => ({
              id,
              league: game.league,
              name: named.get(sourceId)!,
              teamId: teamOf.get(sourceId) ?? null,
            })),
          )
          .onConflictDoNothing()
    }
    for (const [sourceId, id] of playerIds) this.knownPlayers.set(sourceId, id)
    // Sources sometimes give only an id (`#123`); the roster sync knows the name.
    const unnamed = touched.flatMap((i) =>
      i.kind === 'play' ? i.involved.filter((p) => p.name.startsWith('#')) : [],
    )
    if (unnamed.length > 0) {
      const ids = [
        ...new Set(unnamed.flatMap((p) => playerIds.get(p.sourceId) ?? [])),
      ]
      const known = new Map<string, string>()
      for (const part of chunk(ids, IDS_PER_STATEMENT)) {
        const named = await db
          .select({ id: players.id, name: players.name })
          .from(players)
          .where(inArray(players.id, part))
        for (const r of named) known.set(r.id, r.name)
      }
      for (const p of unnamed) {
        const name = known.get(playerIds.get(p.sourceId) ?? '')
        if (name && !name.startsWith('#')) p.name = name
      }
    }
    const box = storedBox(snapshot.box, this.knownPlayers)

    const upserts: Array<ItemRow> = []
    const removedIds: Array<string> = []
    const nextSeen = new Map(seen)
    const remember = (item: SourceItem, id: string, stampedAt?: string) =>
      nextSeen.set(item.key, {
        id,
        ...fingerprint(item),
        ...(item.kind === 'play' && item.involved.length > 0
          ? { involved: item.involved }
          : {}),
        ...(stampedAt ? { stampedAt } : {}),
      })
    // Sources without wall-clock times give estimates (SourceItem
    // .timeEstimated). An item first seen on a live poll happened about now;
    // only a Game's history, backfilled on the first poll, keeps the estimate.
    const backfilling = !(await this.ctx.storage.get<boolean>(POLLED_KEY))
    /** Items this poll is the first to record: candidates for Alerts. */
    const freshIds = new Set<string>()

    for (const change of changes) {
      switch (change.type) {
        case 'added':
        case 'revised': {
          const id = itemId(game.gameId, change.item.key)
          const row = itemRow(game, id, change.item, playerIds)
          let stampedAt: string | undefined
          if (change.type === 'revised') {
            row.revisedAt = now
            stampedAt = change.seen.stampedAt
          } else if (change.item.timeEstimated && !backfilling) {
            stampedAt = now
          }
          if (stampedAt) row.occurredAt = stampedAt
          upserts.push(row)
          if (change.type === 'added') freshIds.add(id)
          remember(change.item, id, stampedAt)
          break
        }
        case 'overturned': {
          // The original stays as it was, struck through; the Overturn is
          // news at the top of the Timeline (CONTEXT.md, "Overturn").
          const original = itemId(game.gameId, change.item.key)
          const news = itemRow(
            game,
            itemId(game.gameId, `overturn:${change.item.key}`),
            change.item,
            playerIds,
          )
          news.kind = 'overturn'
          news.itemKey = `overturn:${change.item.key}`
          news.occurredAt = now
          news.significance = 'scoring'
          news.description = `Overturned: ${change.seen.description}`
          news.overturnOf = original
          freshIds.add(news.id)
          upserts.push(news)
          remember(change.item, original, change.seen.stampedAt)
          break
        }
        case 'removed':
          removedIds.push(change.seen.id)
          nextSeen.delete(change.key)
          break
      }
    }
    const overturnedIds = changes.flatMap((c) =>
      c.type === 'overturned' ? [itemId(game.gameId, c.item.key)] : [],
    )

    // ── Persist (D1 is the record) ──────────────────────────────────────
    const statements: Array<BatchItem<'sqlite'>> = []
    // A box that's only the Plays' never replaces a full one.
    const keepBox =
      snapshot.boxPartial &&
      Boolean(await this.ctx.storage.get<boolean>(FULL_BOX_KEY))
    const situation = storedSituation(snapshot.situation, this.knownPlayers)
    const gameFields = {
      status: snapshot.status,
      awayScore: snapshot.score.away,
      homeScore: snapshot.score.home,
      situation,
      ...(keepBox ? {} : { box }),
      // Only a Source that ranks teams (college football) sets these.
      ...(snapshot.away.rank !== undefined
        ? {
            awayRank: snapshot.away.rank,
            homeRank: snapshot.home.rank ?? null,
            awayConference: snapshot.away.conference ?? null,
            homeConference: snapshot.home.conference ?? null,
          }
        : {}),
    }
    // Most polls change no Play and leave the game as it was: then neither
    // the row (box JSON and all) is rewritten nor a `game` event sent.
    const gameHash = hash(JSON.stringify(gameFields))
    const gameChanged =
      gameHash !== (await this.ctx.storage.get<string>(GAME_HASH_KEY))
    if (gameChanged) {
      statements.push(
        db
          .update(games)
          .set({ ...gameFields, updatedAt: now })
          .where(eq(games.id, game.gameId)),
      )
    }
    for (let i = 0; i < upserts.length; i += ITEM_ROWS_PER_INSERT) {
      statements.push(
        db
          .insert(timelineItems)
          .values(upserts.slice(i, i + ITEM_ROWS_PER_INSERT))
          .onConflictDoUpdate({
            target: timelineItems.id,
            set: ON_CONFLICT_SET,
          }),
      )
    }
    for (const part of chunk(overturnedIds, IDS_PER_STATEMENT)) {
      statements.push(
        db
          .update(timelineItems)
          .set({ status: 'overturned', revisedAt: now })
          .where(inArray(timelineItems.id, part)),
      )
    }
    const affected = [...upserts.map((r) => r.id), ...removedIds]
    for (const part of chunk(affected, IDS_PER_STATEMENT)) {
      statements.push(
        db.delete(itemPlayers).where(inArray(itemPlayers.itemId, part)),
      )
    }
    for (const part of chunk(removedIds, IDS_PER_STATEMENT)) {
      statements.push(
        db.delete(timelineItems).where(inArray(timelineItems.id, part)),
      )
    }
    const links = upserts.flatMap((r) =>
      r.players.map((p) => ({ itemId: r.id, playerId: p.id })),
    )
    for (let i = 0; i < links.length; i += PLAYER_ROWS_PER_INSERT) {
      statements.push(
        db
          .insert(itemPlayers)
          .values(links.slice(i, i + PLAYER_ROWS_PER_INSERT))
          .onConflictDoNothing(),
      )
    }
    // The change log (docs/adr/0013, "Catch-up"): a row per event /live
    // gets, in the same batch, so a change and its cursor commit together.
    const logged: Array<{
      kind: 'upsert' | 'remove' | 'game'
      targetId: string
    }> = [
      ...(gameChanged
        ? [{ kind: 'game' as const, targetId: game.gameId }]
        : []),
      ...[...upserts.map((r) => r.id), ...overturnedIds].map((targetId) => ({
        kind: 'upsert' as const,
        targetId,
      })),
      ...removedIds.map((targetId) => ({ kind: 'remove' as const, targetId })),
    ]
    const logFrom = statements.length
    for (const part of chunk(logged, CHANGE_ROWS_PER_INSERT)) {
      statements.push(
        db
          .insert(timelineChanges)
          .values(
            part.map((c) => ({
              ...c,
              gameId: game.gameId,
              sportsDay: game.sportsDay,
              changedAt: now,
            })),
          )
          .returning({
            seq: timelineChanges.seq,
            kind: timelineChanges.kind,
            targetId: timelineChanges.targetId,
          }),
      )
    }
    /** Each logged change's cursor, by `kind:targetId`. */
    const seqOf = new Map<string, number>()
    if (statements.length > 0) {
      const [first, ...rest] = statements
      const results = await db.batch([first, ...rest])
      for (const rows of results.slice(logFrom) as Array<
        Array<{ seq: number; kind: string; targetId: string }>
      >)
        for (const r of rows) seqOf.set(`${r.kind}:${r.targetId}`, r.seq)
    }
    const seq = (kind: string, id: string) => {
      const at = seqOf.get(`${kind}:${id}`)
      return at === undefined ? {} : { seq: at }
    }

    // Remember only once D1 has the changes, so a failed write is retried.
    await this.ctx.storage.put(
      Object.fromEntries(
        changes.flatMap((c) =>
          c.type === 'removed'
            ? []
            : [[SEEN_PREFIX + c.item.key, nextSeen.get(c.item.key)]],
        ),
      ),
    )
    const removedKeys = changes.flatMap((c) =>
      c.type === 'removed' ? [SEEN_PREFIX + c.key] : [],
    )
    if (removedKeys.length > 0) await this.ctx.storage.delete(removedKeys)
    this.seen = nextSeen
    if (backfilling) await this.ctx.storage.put(POLLED_KEY, true)
    if (gameChanged) await this.ctx.storage.put(GAME_HASH_KEY, gameHash)
    if (box && !snapshot.boxPartial) {
      await this.ctx.storage.put(FULL_BOX_KEY, true)
    }

    // ── Publish (the Hub is a relay, never a store) ─────────────────────
    const overturnedRows = (
      await Promise.all(
        chunk(overturnedIds, IDS_PER_STATEMENT).map((part) =>
          db
            .select()
            .from(timelineItems)
            .where(inArray(timelineItems.id, part)),
        ),
      )
    ).flat()
    const away = {
      ...game.awayTeam,
      colors: teamColors(game.league, game.awayTeam.name),
      rank: snapshot.away.rank ?? null,
      conference: snapshot.away.conference ?? null,
    }
    const home = {
      ...game.homeTeam,
      colors: teamColors(game.league, game.homeTeam.name),
      rank: snapshot.home.rank ?? null,
      conference: snapshot.home.conference ?? null,
    }
    const events: Array<TimelineEvent> = [
      ...(gameChanged
        ? [
            {
              type: 'game' as const,
              ...seq('game', game.gameId),
              game: {
                id: game.gameId,
                league: game.league,
                sportsDay: game.sportsDay,
                status: snapshot.status,
                startsAt: canonicalStart(snapshot.startsAt),
                awayTeam: away,
                homeTeam: home,
                score: snapshot.score,
                situation: apiSituation(game.league, situation),
              },
            },
          ]
        : []),
      ...[...upserts, ...overturnedRows].map((row) => ({
        type: 'upsert' as const,
        ...seq('upsert', row.id),
        item: toTimelineItem(row, away, home),
      })),
      ...removedIds.map((id) => ({
        type: 'remove' as const,
        ...seq('remove', id),
        id,
        gameId: game.gameId,
      })),
    ]
    if (events.length > 0) {
      // The poll doesn't wait on the relay, and the relay failing (the
      // changes are already recorded) must not cost the Alerts below.
      const hub = this.env.LIVE_HUB.get(this.env.LIVE_HUB.idFromName('global'))
      this.ctx.waitUntil(
        Promise.resolve()
          .then(() => hub.publish(events))
          .catch((error: unknown) =>
            reportError(this.env, 'live-hub', error, { gameId: game.gameId }),
          ),
      )
    }

    // Alerts (CONTEXT.md): only news, never backfilled history; a failure
    // here must never stop the Game being tracked.
    if (!backfilling) {
      const fresh = events.flatMap((e) =>
        e.type === 'upsert' &&
        freshIds.has(e.item.id) &&
        isAlertCandidate(e.item, Date.now())
          ? [e.item]
          : [],
      )
      if (fresh.length > 0) {
        await this.sendAlerts(db, fresh).catch((error: unknown) =>
          reportError(this.env, 'alerts', error, { gameId: game.gameId }),
        )
      }
    }
    if (!backfilling) {
      await this.signalActivities(game, snapshot, situation, events, freshIds)
    }
    // The cap only matters while a Game can still score.
    if (snapshot.status === 'final') {
      await this.ctx.storage.delete(ALERT_LOG_KEY)
    }
    return items
  }

  /**
   * Tell watching Live Activities (docs/adr/0014) what changed: only when
   * the status, score or clock moved, or a fresh Play is worth showing (an
   * Alert candidate or a Notable Play), so a quiet poll costs nothing. The
   * activity paces what it sends to Hark; a failure here never stops the
   * Game being tracked.
   */
  private async signalActivities(
    game: TrackRequest,
    snapshot: GameSnapshot,
    situation: GameSnapshot['situation'],
    events: ReadonlyArray<TimelineEvent>,
    freshIds: ReadonlySet<string>,
  ): Promise<void> {
    const watchers =
      (await this.ctx.storage.get<Record<string, number>>(WATCHERS_KEY)) ?? {}
    const now = Date.now()
    const viewers = Object.keys(watchers).filter((id) => watchers[id] > now)
    if (viewers.length === 0) return
    const plays = events.flatMap((e) =>
      e.type === 'upsert' &&
      freshIds.has(e.item.id) &&
      e.item.headline &&
      (isAlertCandidate(e.item, now) ||
        (e.item.kind === 'play' &&
          e.item.significance === 'notable' &&
          e.item.status === 'active'))
        ? [e.item]
        : [],
    )
    const latest = plays.reduce<TimelineItem | null>(
      (a, p) => (!a || p.sequence > a.sequence ? p : a),
      null,
    )
    const signal: GameSignal = {
      gameId: game.gameId,
      status: snapshot.status,
      score: snapshot.score,
      segmentLabel: situation?.segmentLabel ?? null,
      play: latest
        ? {
            id: latest.id,
            headline: latest.headline!,
            text: latest.summary,
            at: now,
          }
        : null,
    }
    const key = `${signal.status}|${signal.score.away}|${signal.score.home}|${signal.segmentLabel}`
    if (key === this.signalled && !signal.play) return
    this.signalled = key
    this.ctx.waitUntil(
      Promise.allSettled(
        viewers.map((id) =>
          this.env.LIVE_ACTIVITY.get(
            this.env.LIVE_ACTIVITY.idFromName(id),
          ).onGame(signal),
        ),
      ).then((results) => {
        for (const r of results)
          if (r.status === 'rejected')
            console.warn('[live-activity] signal failed', String(r.reason))
      }),
    )
  }

  /**
   * Deliver Alerts for this Game, at most ALERTS_PER_WINDOW per Viewer per
   * ALERT_WINDOW_MS so a blowout can't buzz anyone endlessly; Finals always
   * go through.
   */
  private async sendAlerts(
    db: Database,
    items: Array<TimelineItem>,
  ): Promise<void> {
    const keys = vapidKeys(this.env)
    if (!keys) return
    const log =
      (await this.ctx.storage.get<Record<string, Array<number>>>(
        ALERT_LOG_KEY,
      )) ?? {}
    const now = Date.now()
    const allow = (viewerId: string, final: boolean) => {
      const recent = (log[viewerId] ?? []).filter(
        (t) => now - t < ALERT_WINDOW_MS,
      )
      if (!final && recent.length >= ALERTS_PER_WINDOW)
        return Promise.resolve(false)
      log[viewerId] = [...recent, now]
      return Promise.resolve(true)
    }
    const failures = new PushFailures()
    const result = await deliverAlerts(db, keys, items, allow, failures)
    await this.ctx.storage.put(ALERT_LOG_KEY, log)
    if (result.sent > 0 || result.pruned > 0) console.log('Alerts sent', result)
    await failures.report(this.env, 'alerts', { gameId: items[0]?.gameId })
  }
}

/**
 * The break a snapshot is in, if any. A Game whose Final is already among
 * its items is over even while its status hasn't caught up (ESPN marks a
 * game "post" a little after its last play): nothing more is coming, so it
 * waits as at halftime for the status to turn.
 */
export function pauseOf(snapshot: GameSnapshot): Pause | undefined {
  if (snapshot.status !== 'live') return undefined
  const ended = snapshot.items.some(
    (i) => i.kind === 'milestone' && i.milestone === 'final',
  )
  return ended ? 'long' : snapshot.pause
}

function storedBox(
  box: SourceBox | null,
  ids: ReadonlyMap<string, string>,
): GameBox | null {
  if (!box) return null
  return {
    linescore: box.linescore,
    tables: box.tables.map((t) => ({
      ...t,
      rows: t.rows.map((r) => ({
        ...r,
        player: { id: ids.get(r.player.sourceId) ?? null, name: r.player.name },
      })),
    })),
    ...(box.teamStats ? { teamStats: box.teamStats } : {}),
  }
}

/**
 * Columns an upsert may overwrite (everything but the identity columns).
 * `status` stays out: an Overturned Play stays struck through (CONTEXT.md,
 * "Overturn"), and a later Revision only changes its facts ("Revision").
 */
const UPDATABLE_COLUMNS = [
  'sequence',
  'occurred_at',
  'segment_label',
  'side',
  'away_score',
  'home_score',
  'description',
  'play_type',
  'significance',
  'milestone',
  'revised_at',
  'players',
  'detail',
] as const

/**
 * The upsert's `set`, keyed by Drizzle field name (revisedAt, playType…):
 * Drizzle silently drops keys that aren't, which the SQL names are.
 */
const ON_CONFLICT_SET = Object.fromEntries(
  Object.entries(getTableColumns(timelineItems)).flatMap(([field, column]) =>
    (UPDATABLE_COLUMNS as ReadonlyArray<string>).includes(column.name)
      ? [[field, sql.raw(`excluded.${column.name}`)]]
      : [],
  ),
)
