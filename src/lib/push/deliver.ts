/**
 * Delivering play Alerts (CONTEXT.md, "Alert"): find the devices whose
 * Viewers' Team or Player Follows cover an item, whose open Predictions
 * depend on its Game, or with a Starter in it in a Fantasy Matchup; keep
 * those each Viewer's Alert levels allow; push one Alert a device, its
 * title naming the source. Called by LiveGame for news it just recorded.
 */

import { and, eq, inArray, or, sql } from 'drizzle-orm'
import {
  DEFAULT_LEVELS,
  alertMessage,
  fantasyEvent,
  isFollowingAlertable,
  isPredictionPlayAlertable,
} from './alerts'
import { pushService } from './failures'
import { phoneOf } from './apns'
import { forgetDevices, sendAlert } from './send'
import type { AlertLevels, AlertReason } from './alerts'
import type { Database } from '@/lib/db'
import type { TimelineItem } from '@/lib/model/timeline'
import type { AlertSenders } from './send'
import type { PushFailures } from './failures'
import { safeMessage } from '@/lib/ops/redact'
import {
  alertSettings,
  fantasyLeagues,
  fantasyPlayers,
  follows,
  itemPlayers,
  kalshiMarkets,
  predictionLegs,
  predictions,
  pushSubscriptions,
  timelineItems,
} from '@/lib/db/schema'
import { sealer } from '@/lib/sealed/keys'

interface Recipient {
  endpoint: string
  viewerId: string
  p256dh: string
  auth: string
}

/** Each Viewer's Alert levels (the defaults until they change them). */
export async function alertLevels(
  db: Database,
  viewerIds: ReadonlyArray<string>,
): Promise<Map<string, AlertLevels>> {
  const out = new Map<string, AlertLevels>()
  const ids = [...new Set(viewerIds)]
  for (let i = 0; i < ids.length; i += 80) {
    const rows = await db
      .select()
      .from(alertSettings)
      .where(inArray(alertSettings.viewerId, ids.slice(i, i + 80)))
    for (const r of rows) out.set(r.viewerId, r)
  }
  for (const id of ids) if (!out.has(id)) out.set(id, DEFAULT_LEVELS)
  return out
}

/**
 * Devices of Viewers with an open Prediction resting on this Game, each
 * with a line about their Prediction ("Browns win: 63%").
 */
async function predictionRecipients(
  db: Database,
  item: TimelineItem,
): Promise<Array<Recipient & { reason: AlertReason }>> {
  const s = await sealer(db, 'everyone')
  const rows = await db
    .selectDistinct({
      endpoint: pushSubscriptions.endpoint,
      viewerId: pushSubscriptions.viewerId,
      p256dh: pushSubscriptions.p256dh,
      auth: pushSubscriptions.auth,
      prediction: {
        id: predictions.id,
        title: predictions.title,
        side: predictions.side,
        marketTicker: predictions.marketTicker,
      },
    })
    .from(pushSubscriptions)
    .innerJoin(
      predictions,
      and(
        eq(predictions.viewerId, pushSubscriptions.viewerId),
        eq(predictions.status, 'open'),
      ),
    )
    .innerJoin(
      predictionLegs,
      and(
        eq(predictionLegs.predictionId, predictions.id),
        s.any(predictionLegs.gameId, [item.gameId]),
      ),
    )
  if (rows.length === 0) return []
  const held = rows.map((r) => ({
    ...r,
    prediction: s.open(predictions, r.prediction),
  }))
  const markets = new Map(
    (
      await db
        .select({
          ticker: kalshiMarkets.ticker,
          yesBid: kalshiMarkets.yesBid,
          yesAsk: kalshiMarkets.yesAsk,
        })
        .from(kalshiMarkets)
        .where(
          s.any(kalshiMarkets.ticker, [
            ...new Set(held.map((r) => r.prediction.marketTicker)),
          ]),
        )
    ).map((row) => {
      const m = s.open(kalshiMarkets, row)
      return [m.ticker, m]
    }),
  )
  const byEndpoint = new Map<string, Recipient & { reason: AlertReason }>()
  for (const { prediction: p, ...r } of held) {
    if (byEndpoint.has(r.endpoint)) continue
    const m = markets.get(p.marketTicker)
    const yes =
      m && m.yesBid !== null && m.yesAsk !== null
        ? (m.yesBid + m.yesAsk) / 2
        : null
    const chance = yes === null ? null : p.side === 'yes' ? yes : 1 - yes
    byEndpoint.set(r.endpoint, {
      endpoint: r.endpoint,
      viewerId: r.viewerId,
      p256dh: r.p256dh,
      auth: r.auth,
      reason: {
        source: 'prediction',
        predictionId: p.id,
        prediction:
          chance === null
            ? p.title
            : `${p.title}: ${Math.round(chance * 100)}%`,
      },
    })
  }
  return [...byEndpoint.values()]
}

async function recipients(
  db: Database,
  item: TimelineItem,
): Promise<Array<Recipient>> {
  const teamIds = [item.awayTeam.id, item.homeTeam.id]
  const byPlayer =
    item.kind === 'milestone'
      ? // A Final: any followed Player who took part in the Game.
        inArray(
          follows.target,
          db
            .select({ id: itemPlayers.playerId })
            .from(itemPlayers)
            .innerJoin(timelineItems, eq(timelineItems.id, itemPlayers.itemId))
            .where(eq(timelineItems.gameId, item.gameId)),
        )
      : item.players.length > 0
        ? inArray(
            follows.target,
            item.players.map((p) => p.id),
          )
        : sql`0`
  return db
    .selectDistinct({
      endpoint: pushSubscriptions.endpoint,
      viewerId: pushSubscriptions.viewerId,
      p256dh: pushSubscriptions.p256dh,
      auth: pushSubscriptions.auth,
    })
    .from(pushSubscriptions)
    .innerJoin(follows, eq(follows.viewerId, pushSubscriptions.viewerId))
    .where(
      or(
        and(eq(follows.kind, 'team'), inArray(follows.target, teamIds)),
        and(eq(follows.kind, 'player'), byPlayer),
      ),
    )
}

/**
 * Devices of Viewers with a Starter in this play in one of their Matchups
 * (theirs or their opponent's), with a line about it ("Your Stafford ·
 * TA 98.4–87.2 TB").
 */
async function fantasyRecipients(
  db: Database,
  item: TimelineItem,
  { levels, prime }: AlertLevelCache,
  now: number,
): Promise<Array<Recipient & { reason: AlertReason }>> {
  const ids = item.players.map((p) => p.id)
  if (ids.length === 0) return []
  const s = await sealer(db, 'everyone')
  const found = await db
    .select({
      endpoint: pushSubscriptions.endpoint,
      viewerId: pushSubscriptions.viewerId,
      p256dh: pushSubscriptions.p256dh,
      auth: pushSubscriptions.auth,
      side: fantasyPlayers.side,
      player: {
        leagueRowId: fantasyPlayers.leagueRowId,
        playerId: fantasyPlayers.playerId,
      },
      league: { id: fantasyLeagues.id, matchup: fantasyLeagues.matchup },
    })
    .from(fantasyPlayers)
    .innerJoin(
      fantasyLeagues,
      and(
        eq(fantasyLeagues.id, fantasyPlayers.leagueRowId),
        eq(fantasyLeagues.enabled, true),
      ),
    )
    .innerJoin(
      pushSubscriptions,
      eq(pushSubscriptions.viewerId, fantasyLeagues.viewerId),
    )
    .where(
      and(
        eq(fantasyPlayers.starter, true),
        s.any(fantasyPlayers.playerId, ids),
      ),
    )
  const rows = found.map(({ player, league, ...r }) => ({
    ...r,
    ...s.open(fantasyPlayers, player),
    matchup: s.open(fantasyLeagues, league).matchup,
  }))
  // Every Viewer whose levels the loop below asks for, read together.
  await prime(rows.flatMap((r) => (r.playerId ? [r.viewerId] : [])))
  const byEndpoint = new Map<string, Recipient & { reason: AlertReason }>()
  // The Viewer's own Starter wins over their opponent's in one play.
  for (const r of [...rows].sort((a, b) =>
    a.side === b.side ? 0 : a.side === 'mine' ? -1 : 1,
  )) {
    if (byEndpoint.has(r.endpoint) || !r.playerId) continue
    const level = (await levels(r.viewerId)).fantasy
    const event = fantasyEvent(item, r.playerId, r.side, level, now)
    if (!event) continue
    const m = r.matchup
    const name =
      item.players
        .find((p) => p.id === r.playerId)
        ?.name.split(' ')
        .at(-1) ?? 'player'
    byEndpoint.set(r.endpoint, {
      endpoint: r.endpoint,
      viewerId: r.viewerId,
      p256dh: r.p256dh,
      auth: r.auth,
      reason: {
        source: 'fantasy',
        side: r.side,
        matchupId: r.leagueRowId,
        player: name,
        event,
        matchup:
          m && m.opponent
            ? `${m.leagueName} ${m.mine.score}–${m.opponent.score}`
            : null,
      },
    })
  }
  return [...byEndpoint.values()]
}

/**
 * Viewers' Alert levels for one delivery, each Viewer read once: `prime`
 * reads every one not yet read together (80 a statement), `levels` answers
 * one (reading it first if it wasn't primed).
 */
interface AlertLevelCache {
  levels: (viewerId: string) => Promise<AlertLevels>
  prime: (viewerIds: ReadonlyArray<string>) => Promise<void>
}

function alertLevelCache(db: Database): AlertLevelCache {
  const cache = new Map<string, AlertLevels>()
  const prime = async (viewerIds: ReadonlyArray<string>) => {
    const missing = [...new Set(viewerIds)].filter((id) => !cache.has(id))
    if (missing.length === 0) return
    for (const [id, l] of await alertLevels(db, missing)) cache.set(id, l)
  }
  return {
    prime,
    levels: async (viewerId) => {
      if (!cache.has(viewerId)) await prime([viewerId])
      return cache.get(viewerId)!
    },
  }
}

export interface Delivery {
  sent: number
  pruned: number
}

/**
 * Push each item to its recipients. `allow` lets the caller cap how often
 * a Viewer hears about one Game (Finals should always be allowed); it's
 * asked once an item a Viewer, however many devices they have.
 */
export async function deliverAlerts(
  db: Database,
  senders: AlertSenders,
  items: ReadonlyArray<TimelineItem>,
  allow: (viewerId: string, final: boolean) => Promise<boolean>,
  /** Gathers pushes a push service refused, for the caller to report. */
  failures?: PushFailures,
  /**
   * Takes the iPhones' sends, still running, so the caller doesn't wait on
   * Apple; otherwise they're waited for and counted here.
   */
  phonesLater?: (work: Promise<Delivery>) => void,
): Promise<Delivery> {
  const now = Date.now()
  const levelCache = alertLevelCache(db)
  const { levels, prime } = levelCache
  const push = async (
    item: TimelineItem,
    to: ReadonlyArray<Recipient & { reason: AlertReason }>,
    gone: Set<string>,
  ): Promise<number> => {
    const results = await Promise.allSettled(
      to.map((r) =>
        sendAlert(r, alertMessage(item, r.reason), senders, {
          topic: item.gameId,
          onFailed: failures?.note,
          moment: {
            viewerId: r.viewerId,
            id: item.id,
            gameIds: [item.gameId],
          },
        }),
      ),
    )
    let sent = 0
    results.forEach((res, i) => {
      if (res.status === 'fulfilled' && res.value === 'sent') sent++
      if (res.status === 'fulfilled' && res.value === 'gone')
        gone.add(to[i].endpoint)
      if (res.status === 'rejected') {
        console.error('Alert push failed', safeMessage(res.reason))
        failures?.noteThrown(pushService(to[i].endpoint))
      }
    })
    return sent
  }
  let sent = 0
  const gone = new Set<string>()
  const phones: Array<
    [TimelineItem, Array<Recipient & { reason: AlertReason }>]
  > = []
  for (const item of items) {
    // One Alert a device, the most personal source first: a Starter, then
    // a Prediction, then a Follow.
    const targets = new Map<string, Recipient & { reason: AlertReason }>()
    const add = (r: Recipient & { reason: AlertReason }) => {
      if (!targets.has(r.endpoint)) targets.set(r.endpoint, r)
    }
    if (item.kind === 'play' && item.players.length > 0)
      for (const r of await fantasyRecipients(db, item, levelCache, now)) add(r)
    if (item.kind === 'play' && item.significance === 'scoring') {
      const predicting = await predictionRecipients(db, item)
      await prime(predicting.map((r) => r.viewerId))
      for (const r of predicting)
        if (
          isPredictionPlayAlertable(
            item,
            (await levels(r.viewerId)).predictions,
            now,
          )
        )
          add(r)
    }
    const following = await recipients(db, item)
    await prime(following.map((r) => r.viewerId))
    for (const r of following)
      if (isFollowingAlertable(item, (await levels(r.viewerId)).following, now))
        add({ ...r, reason: { source: 'following' } })
    const heard = new Map<string, boolean>()
    const allowed: Array<Recipient & { reason: AlertReason }> = []
    for (const r of targets.values()) {
      if (!heard.has(r.viewerId))
        heard.set(
          r.viewerId,
          await allow(r.viewerId, item.kind === 'milestone'),
        )
      if (heard.get(r.viewerId)) allowed.push(r)
    }
    const toPhones = allowed.filter((r) => phoneOf(r.endpoint))
    if (toPhones.length > 0) phones.push([item, toPhones])
    sent += await push(
      item,
      allowed.filter((r) => !phoneOf(r.endpoint)),
      gone,
    )
  }
  await forgetDevices(db, gone)
  const web = { sent, pruned: gone.size }
  if (phones.length === 0) return web
  // In order, so the newest Alert about a Game is the one left showing.
  const work = (async (): Promise<Delivery> => {
    const dead = new Set<string>()
    let reached = 0
    for (const [item, to] of phones) reached += await push(item, to, dead)
    await forgetDevices(db, dead)
    return { sent: reached, pruned: dead.size }
  })()
  if (phonesLater) {
    phonesLater(work)
    return web
  }
  const done = await work
  return { sent: web.sent + done.sent, pruned: web.pruned + done.pruned }
}
