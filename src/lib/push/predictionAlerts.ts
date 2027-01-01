/**
 * Prediction Alerts at their key moments (CONTEXT.md, "Alert"): the odds
 * on the Viewer's side swinging by ODDS_SWING since they last heard, a
 * Combo's Leg hitting or missing, and the Prediction's result. Read from
 * Kalshi's prices and markets, not plays: run by the Scheduler after each
 * price refresh. Server only.
 *
 * A Prediction is first seen silently (its odds become the baseline, its
 * settled Legs marked), so turning this on never replays history.
 */

import { and, desc, eq, gte, inArray, or } from 'drizzle-orm'
import { alertLevels } from './deliver'
import { PushFailures, pushService } from './failures'
import { alertSenders, forgetDevices, sendAlert } from './send'
import type { AlertMessage } from './alerts'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { OpsEnv } from '@/lib/ops/errors'
import type { Sealer } from '@/lib/sealed/sealer'
import { legState } from '@/lib/kalshi/legState'
import { bookChance, predictionYesChance } from '@/lib/kalshi/pricing'
import { dbFromD1 } from '@/lib/db'
import { chunk } from '@/lib/live/identity'
import { cardSender } from '@/lib/liveCard/send'
import {
  alertMarks,
  kalshiMarkets,
  predictionLegs,
  predictions,
  pushSubscriptions,
  timelineItems,
} from '@/lib/db/schema'
import { sealer } from '@/lib/sealed/keys'
import { MARKET_PRICES } from '@/lib/kalshi/markets'

/**
 * A move this large in the Viewer's chance (0–1) is worth an Alert, at
 * most once per SWING_COOLDOWN_MS a Prediction. Tuned against a real
 * Saturday's prices: 10 points made 51 Alerts from four Predictions; 20
 * points with a 20-minute rest made 11.
 */
const ODDS_SWING = 0.2
const SWING_COOLDOWN_MS = 20 * 60_000
/** Results older than this when first noticed aren't news. */
const RESULT_FRESH_MS = 3 * 3_600_000
/** A Scoring Play this recent explains an odds swing. */
const RECENT_PLAY_MS = 10 * 60_000

const pct = (n: number) => `${Math.round(n * 100)}%`
const money = (n: number) =>
  `${n < 0 ? '−' : '+'}$${Math.abs(n).toFixed(2).replace(/\.00$/, '')}`

/** "Browns win: 63% ▲11". */
export function swingTitle(title: string, chance: number, was: number): string {
  const move = Math.round((chance - was) * 100)
  return `PREDICTION · ${title}: ${pct(chance)} ${move > 0 ? '▲' : '▼'}${Math.abs(move)}`
}

interface Pending {
  viewerId: string
  message: AlertMessage
  mark?: Array<string>
  /** The same until it's sent, for a Live Activity (docs/adr/0017). */
  id: string
  gameIds: Array<string>
}

export async function sendPredictionAlerts(
  env: OpsEnv,
  /** Only this Viewer's (their ViewerSync); every Viewer's when unset. */
  viewerId?: string,
): Promise<number> {
  const configured = alertSenders(env as CloudflareEnv)
  if (!configured) return 0
  const db = dbFromD1(env.DB)
  const senders = {
    ...configured,
    cards: cardSender(env as CloudflareEnv, db),
  }
  const devices = await db
    .select()
    .from(pushSubscriptions)
    .where(viewerId ? eq(pushSubscriptions.viewerId, viewerId) : undefined)
  if (devices.length === 0) return 0
  const levels = await alertLevels(
    db,
    devices.map((d) => d.viewerId),
  )
  const viewers = [...levels]
    .filter(([, l]) => l.predictions !== 'off')
    .map(([id]) => id)
  if (viewers.length === 0) return 0

  const since = new Date(Date.now() - RESULT_FRESH_MS).toISOString()
  const s = await sealer(db, viewers)
  const held = await inChunks(viewers, (part) =>
    db
      .select()
      .from(predictions)
      .where(
        and(
          inArray(predictions.viewerId, part),
          // One sold in full (`closed`) is over: no more news about it.
          or(
            eq(predictions.status, 'open'),
            and(
              eq(predictions.status, 'settled'),
              gte(predictions.settledAt, since),
            ),
          ),
        ),
      ),
  )
  if (held.length === 0) return 0
  const preds = s.opened(predictions, held)
  const legs = s.opened(
    predictionLegs,
    await inChunks(
      preds.map((p) => p.id),
      (part) =>
        db
          .select()
          .from(predictionLegs)
          .where(s.any(predictionLegs.predictionId, part)),
    ),
  )
  const tickers = [
    ...new Set([
      ...preds.map((p) => p.marketTicker),
      ...legs.map((l) => l.marketTicker),
    ]),
  ]
  const markets = new Map(
    (
      await inChunks(tickers, (part) =>
        db
          .select(MARKET_PRICES)
          .from(kalshiMarkets)
          .where(s.any(kalshiMarkets.ticker, part)),
      )
    ).map((row) => {
      const m = s.open(kalshiMarkets, row)
      return [m.ticker, m]
    }),
  )
  const markKeys = preds.flatMap((p) => [
    `settled:${p.id}`,
    `swing:${p.id}`,
    ...legs
      .filter((l) => l.predictionId === p.id)
      .map((l) => `leg:${p.id}:${l.position}`),
  ])
  // As they're stored, and as they were before the person's rows were sealed.
  const markRows = (
    await inChunks(
      [...new Set(markKeys.flatMap((key) => [s.mark(key), key]))],
      (part) =>
        db.select().from(alertMarks).where(inArray(alertMarks.key, part)),
    )
  ).map((m) => ({ ...m, key: s.openMark(m.key) }))
  const marked = new Set(markRows.map((m) => m.key))
  const markedAt = new Map(markRows.map((m) => [m.key, Date.parse(m.at)]))

  const pending: Array<Pending> = []
  const silent: Array<string> = []
  const swung: Array<string> = []
  const baselines: Array<{ id: string; chance: number }> = []
  for (const p of preds) {
    // First sight: remember where things stand, say nothing.
    const firstSight = p.alertChance === null
    const url = `/?scope=predictions&prediction=${encodeURIComponent(p.id)}`
    const tag = `prediction-${p.id}`
    const pLegs = legs
      .filter((l) => l.predictionId === p.id)
      .sort((a, b) => a.position - b.position)
    const settledKey = `settled:${p.id}`
    const gameIds = pLegs.flatMap((l) => (l.gameId ? [l.gameId] : []))

    // The result: a settled Prediction, or a single whose market resolved.
    const own = markets.get(p.marketTicker)
    const resolved =
      p.status !== 'open'
        ? p.result
        : p.kind === 'single' && (own?.result === 'yes' || own?.result === 'no')
          ? own.result === p.side
            ? 'won'
            : 'lost'
          : null
    if (resolved !== null && !marked.has(settledKey)) {
      if (firstSight) silent.push(settledKey)
      else {
        const pnl =
          p.pnl ??
          (resolved === 'won' ? p.contracts - p.cost : (p.payout ?? 0) - p.cost)
        pending.push({
          viewerId: p.viewerId,
          message: {
            title: `PREDICTION · ${{ won: 'Won', lost: 'Lost', void: 'Settled' }[resolved]} ${money(pnl)}`,
            body: p.title,
            url,
            tag,
            final: true,
          },
          mark: [settledKey],
          id: settledKey,
          gameIds,
        })
      }
      continue
    }

    // A Combo's Legs as they resolve.
    if (p.kind === 'combo') {
      const status = (l: (typeof pLegs)[number]) => {
        return legState(l.side, markets.get(l.marketTicker)?.result)
      }
      const hit = pLegs.filter((l) => status(l) === 'won').length
      // A Leg that settled in between takes the full amount off the table.
      const between = pLegs.some((l) => status(l) === 'between')
      const pays = between ? '' : ` · pays $${p.contracts.toFixed(2)}`
      // Lost with its first miss, which is told once. After that its other
      // Legs aren't news, nor its odds. (Settled in between isn't a miss.)
      const missed = pLegs.some((l) => status(l) === 'lost')
      const lost =
        missed ||
        resolved === 'lost' ||
        (own?.result === 'no' && p.side === 'yes') ||
        (own?.result === 'yes' && p.side === 'no')
      let told = marked.has(settledKey)
      let sentLeg = false
      for (const l of pLegs) {
        const now = status(l)
        const key = `leg:${p.id}:${l.position}`
        if ((now !== 'won' && now !== 'lost') || marked.has(key)) continue
        if (lost && !firstSight) {
          if (now === 'won' || told) {
            silent.push(key)
            continue
          }
          told = true
        }
        if (firstSight || sentLeg) {
          // One Leg Alert a pass; the rest wait (or are history).
          if (firstSight) silent.push(key)
          continue
        }
        sentLeg = true
        pending.push({
          viewerId: p.viewerId,
          message:
            now === 'won'
              ? {
                  title: `PREDICTION · Leg hit ✓ ${l.title}`,
                  body: `${hit} of ${pLegs.length} legs in · ${p.title}${pays}`,
                  url,
                  tag,
                  final: true,
                }
              : {
                  title: `PREDICTION · Leg missed ✕ ${l.title}`,
                  body: `Combo lost ${money(-p.cost)} · ${p.title}`,
                  url,
                  tag,
                  final: true,
                },
          // A missed Leg is the Combo's result too.
          mark: now === 'lost' ? [key, settledKey] : [key],
          id: key,
          gameIds: l.gameId ? [l.gameId] : [],
        })
      }
      if (sentLeg || (lost && !firstSight)) continue
    }

    // The odds on the Viewer's side swinging since they last heard.
    if (p.status !== 'open') continue
    const yes = predictionYesChance(
      p.kind,
      own,
      pLegs.map((l) => {
        const lm = markets.get(l.marketTicker)
        return {
          side: l.side,
          yesChance: lm ? bookChance(lm) : null,
          result: lm?.result,
        }
      }),
    )
    const chance = yes === null ? null : p.side === 'yes' ? yes : 1 - yes
    if (chance === null) continue
    if (firstSight) {
      baselines.push({ id: p.id, chance })
      continue
    }
    if (Math.abs(chance - p.alertChance!) < ODDS_SWING) continue
    // Resting since the last swing: the baseline holds until it's over.
    const lastSwing = markedAt.get(`swing:${p.id}`)
    if (lastSwing && Date.now() - lastSwing < SWING_COOLDOWN_MS) continue
    baselines.push({ id: p.id, chance })
    swung.push(`swing:${p.id}`)
    const play = await recentScore(db, gameIds)
    pending.push({
      viewerId: p.viewerId,
      message: {
        title: swingTitle(p.title, chance, p.alertChance!),
        body: play ?? `Was ${pct(p.alertChance!)} when you last heard`,
        url,
        tag,
        final: false,
      },
      id: `swing:${p.id}:${Date.now()}`,
      gameIds,
    })
  }

  const now = new Date().toISOString()
  for (const b of baselines)
    await db
      .update(predictions)
      .set(s.set(predictions, { id: b.id }, { alertChance: b.chance }))
      .where(s.is(predictions.id, b.id))
  // Swing marks hold the time of the last swing Alert: replaced each time.
  for (let i = 0; i < swung.length; i += 40)
    await db
      .insert(alertMarks)
      .values(
        swung.slice(i, i + 40).map((key) => ({ key: s.mark(key), at: now })),
      )
      .onConflictDoUpdate({
        target: alertMarks.key,
        set: { at: now },
      })
  await markAll(db, s, silent, now)

  let sent = 0
  const gone = new Set<string>()
  const failures = new PushFailures()
  /** One-time marks of Alerts a device took: only those are done. */
  const delivered: Array<string> = []
  for (const x of pending) {
    let took = false
    for (const d of devices.filter((dv) => dv.viewerId === x.viewerId)) {
      const result = await sendAlert(d, x.message, senders, {
        topic: x.message.tag,
        onFailed: failures.note,
        moment: { viewerId: x.viewerId, id: x.id, gameIds: x.gameIds },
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
    // A result or Leg no device took is tried again next pass, not lost.
    if (took) delivered.push(...(x.mark ?? []))
  }
  await markAll(db, s, delivered, new Date().toISOString())
  await failures.report(env, 'prediction-alerts', { viewerId })
  await forgetDevices(db, gone)
  return sent
}

/** Mark one-time Alerts as done (a key already marked stays as it was). */
async function markAll(
  db: Database,
  s: Sealer,
  keys: ReadonlyArray<string>,
  at: string,
): Promise<void> {
  for (let i = 0; i < keys.length; i += 40)
    await db
      .insert(alertMarks)
      .values(keys.slice(i, i + 40).map((key) => ({ key: s.mark(key), at })))
      .onConflictDoNothing()
}

/** The latest Scoring Play in these Games, if recent: what moved the odds. */
async function recentScore(
  db: Database,
  gameIds: ReadonlyArray<string>,
): Promise<string | null> {
  if (gameIds.length === 0) return null
  const row = await db
    .select({
      description: timelineItems.description,
      occurredAt: timelineItems.occurredAt,
    })
    .from(timelineItems)
    .where(
      and(
        inArray(timelineItems.gameId, [...new Set(gameIds)].slice(0, 80)),
        eq(timelineItems.significance, 'scoring'),
        eq(timelineItems.status, 'active'),
      ),
    )
    .orderBy(desc(timelineItems.occurredAt))
    .limit(1)
    .get()
  if (!row || Date.now() - Date.parse(row.occurredAt) > RECENT_PLAY_MS)
    return null
  return row.description
}

/** Ids per `inArray`, with room for a statement's other values (D1 binds 100). */
const CHUNK = 80

async function inChunks<T>(
  ids: ReadonlyArray<string>,
  query: (part: Array<string>) => Promise<Array<T>>,
): Promise<Array<T>> {
  const out: Array<T> = []
  for (const part of chunk(ids, CHUNK)) out.push(...(await query(part)))
  return out
}
