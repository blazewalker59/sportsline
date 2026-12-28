/**
 * A Game on Kalshi (lib/kalshi/gameLines.ts) for its Game Detail, read with
 * the service account. Server-only.
 */

import type { CloudflareEnv, Database } from '@/lib/db'
import type {
  FoundEvent,
  GameKalshi,
  KalshiEvent,
} from '@/lib/kalshi/gameLines'
import type { KalshiMarket } from '@/lib/kalshi/client'
import type { GameSummary } from '@/lib/model/timeline'
import type { League } from '@/lib/model/types'
import { signedGet } from '@/lib/kalshi/client'
import {
  eventTickers,
  findGameEvent,
  gameLines,
  winnerSeries,
} from '@/lib/kalshi/gameLines'
import { reportError } from '@/lib/ops/errors'
import { serviceAccount } from '@/lib/sharp/kalshi'

type Get = <T>(path: string) => Promise<T>

const EVENTS_MS = 10 * 60_000
const LINES_MS = 15_000
const FAILED_MS = 30_000
/** The page never waits longer than this for Kalshi. */
const WAIT_MS = 2_500

/**
 * Per isolate, as games/preview.ts keeps its reads: results only, since a
 * Worker can't await another request's I/O.
 */
const events = new Map<League, { until: number; list: Array<KalshiEvent> }>()
const lines = new Map<string, { until: number; kalshi: GameKalshi | null }>()

export function clearKalshiLines() {
  events.clear()
  lines.clear()
}

async function eventsOf(get: Get, league: League, now: number) {
  const kept = events.get(league)
  if (kept && kept.until > now) return kept.list
  const list: Array<KalshiEvent> = []
  let cursor = ''
  for (let page = 0; page < 5; page++) {
    const r = await get<{ events?: Array<KalshiEvent>; cursor?: string }>(
      `/events?series_ticker=${winnerSeries(league)}&status=open&limit=200${cursor ? `&cursor=${encodeURIComponent(cursor)}` : ''}`,
    )
    list.push(...(r.events ?? []))
    cursor = r.cursor ?? ''
    if (!cursor) break
  }
  events.set(league, { until: now + EVENTS_MS, list })
  return list
}

async function linesOf(get: Get, event: FoundEvent): Promise<GameKalshi> {
  const read = (ticker: string) =>
    get<{ markets?: Array<KalshiMarket> }>(
      `/markets?event_ticker=${ticker}&status=open&limit=200`,
    ).then(
      (r) => r.markets ?? [],
      // Its page is worth having without one of its prices.
      () => [],
    )
  const [winner, spread, total] = await Promise.all(
    eventTickers(event.ticker).map(read),
  )
  return gameLines(event, { winner, spread, total })
}

/** The Game's page and prices; null when Kalshi has none, or doesn't answer. */
export async function readGameKalshi(
  { db, env }: { db: Database; env: CloudflareEnv },
  game: GameSummary,
  { now = Date.now(), get }: { now?: number; get?: Get } = {},
): Promise<GameKalshi | null> {
  for (const [k, v] of lines) if (v.until <= now) lines.delete(k)
  const kept = lines.get(game.id)
  if (kept) return kept.kalshi
  const read = async () => {
    let ask = get
    if (!ask) {
      const account = await serviceAccount(env, db)
      if (!account) return null
      ask = (path) => signedGet(account, path)
    }
    const event = findGameEvent(await eventsOf(ask, game.league, now), game)
    return event && linesOf(ask, event)
  }
  let timer: ReturnType<typeof setTimeout> | undefined
  try {
    const kalshi = await Promise.race([
      read(),
      new Promise<never>((_, no) => {
        timer = setTimeout(() => no(new Error('Kalshi took too long')), WAIT_MS)
      }),
    ])
    lines.set(game.id, { until: now + LINES_MS, kalshi })
    return kalshi
  } catch (error) {
    lines.set(game.id, { until: now + FAILED_MS, kalshi: null })
    await reportError(env, 'kalshi', error, {
      step: 'game-lines',
      league: game.league,
    })
    return null
  } finally {
    clearTimeout(timer)
  }
}
