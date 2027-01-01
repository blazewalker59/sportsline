/**
 * A LiveGame's side of Live Activities (docs/adr/0017): whose cards its
 * Game is on, and telling each LiveCard when what a card shows changes.
 * Costs a LiveGame two small reads every five minutes while no phone has
 * cards on. Server only.
 */

import { cardTeam, segmentOf } from './facts'
import { interestedIn } from './interest'
import { percent } from './legs'
import { cardOf } from './phones'
import type { CardGame, CardStakeIn } from './facts'
import type { TrackRequest } from '@/lib/live/LiveGame'
import type { CloudflareEnv } from '@/lib/db'
import type { GameSnapshot } from '@/lib/model/types'
import { safeMessage } from '@/lib/ops/redact'
import { dbFromD1 } from '@/lib/db'
import { sealer } from '@/lib/sealed/keys'
import { SHARED } from '@/lib/sealed/tables'
import { canonicalStart } from '@/lib/time/instant'

const KEY = 'cards'
/** New Follows, Lineups, Predictions and phones are noticed this often. */
export const INTEREST_EVERY_MS = 5 * 60_000
/** A clock or a Play alone is told this often… */
const MINOR_EVERY_MS = 55_000
/** …sooner to someone with a Prediction on it: a Leg may just have hit. */
const LEGS_EVERY_MS = 15_000
/** …and nothing new, this often: a card not told goes out of date. */
const HEARTBEAT_MS = 150_000

interface Watcher {
  /** Null: no longer theirs, and their card is still to be told. */
  stake: CardStakeIn | null
  prompt: string
  minor: string
  at: number
}

interface Watching {
  rev: number
  checkedAt: number
  viewers: Record<string, Watcher>
}

export function cardGame(
  game: TrackRequest,
  snapshot: GameSnapshot,
): CardGame | null {
  const { status, score, items } = snapshot
  if (status === 'scheduled') return null
  let latest: GameSnapshot['items'][number] | null = null
  for (const item of items)
    if (
      item.kind === 'play' &&
      item.description &&
      (!latest || item.sequence > latest.sequence)
    )
      latest = item
  return {
    id: game.gameId,
    league: game.league,
    status,
    startsAt: canonicalStart(snapshot.startsAt),
    sportsDay: game.sportsDay,
    label: snapshot.situation?.segmentLabel ?? null,
    away: cardTeam(game.league, game.awayTeam, score.away),
    home: cardTeam(game.league, game.homeTeam, score.home),
    winChance:
      snapshot.homeWinChance === undefined
        ? null
        : percent(snapshot.homeWinChance),
    text: latest?.description.slice(0, 200) ?? null,
  }
}

export class CardWatch {
  private last: Promise<void> = Promise.resolve()

  constructor(
    private storage: DurableObjectStorage,
    private env: CloudflareEnv,
  ) {}

  /** After each poll, in turn. Never throws: a poll mustn't fail for it. */
  tell(game: TrackRequest, snapshot: GameSnapshot): Promise<void> {
    const next = this.last.then(() =>
      this.run(game, snapshot).catch((error: unknown) => {
        console.warn(
          '[live-card] cards not told',
          game.gameId,
          safeMessage(error),
        )
      }),
    )
    this.last = next
    return next
  }

  private async run(game: TrackRequest, snapshot: GameSnapshot): Promise<void> {
    if (!(this.env.LIVE_CARD as unknown)) return
    const facts = cardGame(game, snapshot)
    if (!facts) return
    const on = facts.status === 'live' || facts.status === 'delayed'
    // Whose cards, and what each has on this Game: sealed as their rows are.
    const s = await sealer(dbFromD1(this.env.DB), SHARED)
    const kept = s.openValue(
      SHARED,
      `cards|${game.gameId}`,
      await this.storage.get(KEY),
    ) as Watching | undefined
    if (!kept && !on) return
    const w = kept ?? { rev: 0, checkedAt: 0, viewers: {} }
    const now = Date.now()
    let changed = false
    if (on && now - w.checkedAt >= INTEREST_EVERY_MS) {
      const interested = await interestedIn(dbFromD1(this.env.DB), {
        id: game.gameId,
        teamIds: [game.awayTeam.id, game.homeTeam.id],
      })
      w.checkedAt = now
      changed = true
      for (const [viewerId, stake] of interested) {
        const before = w.viewers[viewerId] as Watcher | undefined
        const same = JSON.stringify(before?.stake) === JSON.stringify(stake)
        w.viewers[viewerId] =
          before && same ? before : { stake, prompt: '', minor: '', at: 0 }
      }
      for (const [viewerId, v] of Object.entries(w.viewers))
        if (!interested.has(viewerId) && v.stake)
          w.viewers[viewerId] = { stake: null, prompt: '', minor: '', at: 0 }
    }
    const { period, clock } = segmentOf(facts.league, facts.label)
    const prompt = JSON.stringify([
      facts.status,
      facts.away.score,
      facts.home.score,
      period,
    ])
    const minor = JSON.stringify([clock, facts.text])
    const due = Object.entries(w.viewers).filter(
      ([, v]) =>
        v.prompt !== prompt ||
        (on &&
          ((v.minor !== minor &&
            now - v.at >=
              (v.stake?.prediction ? LEGS_EVERY_MS : MINOR_EVERY_MS)) ||
            now - v.at >= HEARTBEAT_MS)),
    )
    if (due.length > 0) {
      // Always later than any before, even from another of this object's lives.
      w.rev = Math.max(w.rev + 1, now)
      changed = true
      await Promise.all(
        due.map(async ([viewerId, v]) => {
          const send = () =>
            cardOf(this.env, viewerId)!.game(viewerId, {
              game: facts,
              rev: w.rev,
              stake: v.stake,
            })
          try {
            await send().catch(send)
          } catch (error) {
            // Due again on the next poll. After a Final's there may be none:
            // the LiveCard checks its Games against D1 by itself.
            console.warn('[live-card] card not told', safeMessage(error))
            return
          }
          if (!v.stake) delete w.viewers[viewerId]
          else Object.assign(v, { prompt, minor, at: now })
        }),
      )
    }
    if (changed)
      await this.storage.put(
        KEY,
        s.sealValue(SHARED, `cards|${game.gameId}`, w),
      )
  }
}
