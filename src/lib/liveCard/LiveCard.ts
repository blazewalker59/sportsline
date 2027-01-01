/// <reference types="@cloudflare/workers-types" />
/**
 * One Viewer's Live Activity card, on each of their iPhones (docs/adr/0017).
 * The only thing that starts, updates or ends a card, and the only one that
 * decides whether a moment lights the card or is an ordinary Alert, so
 * several LiveGames can feed one card without racing.
 *
 * LiveGames hand it their Games (`game`) and Alerts for its phones
 * (`moment`); the app hands it update tokens (`confirm`) and says a card is
 * gone (`removed`). It sends on its alarm, one push at a time, and never
 * holds a timer, so it costs nothing between them.
 *
 * Apple taking a push proves nothing. A card is up only once the phone has
 * sent back that card's update token; until then moments stay Alerts.
 */

import { DurableObject } from 'cloudflare:workers'
import { eq, inArray } from 'drizzle-orm'
import { ATTRIBUTES_TYPE, pushCard } from './apple'
import { registeredPhones } from './phones'
import { forRevision } from './legs'
import { readStakes } from './stakes'
import { cardsOn } from './switch'
import {
  FINAL_STAYS_MS,
  MOMENT_HOLDS_MS,
  SCORED_MS,
  buildView,
  chooseLarge,
  fitState,
  hasLeft,
  isOn,
} from './view'
import { cardWords } from './words'
import type { CardAnswer } from './apple'
import type { CardGame, CardStakeIn } from './facts'
import type { RegisteredPhone } from './phones'
import type { CardStake, CardState } from './schema'
import type { KeptGame, Large, Moment, View } from './view'
import type { CardWords } from './words'
import type { PushMessage } from '@/lib/push/apns'
import type { PushResult } from '@/lib/push/webpush'
import type { CloudflareEnv } from '@/lib/db'
import { safeMessage } from '@/lib/ops/redact'
import { dbFromD1 } from '@/lib/db'
import { games, liveActivityPhones } from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'
import { phoneOf, sendApns } from '@/lib/push/apns'
import { alertSenders, forgetDevices } from '@/lib/push/send'
import { PushFailures } from '@/lib/push/failures'
import { registerSealing, sealer } from '@/lib/sealed/keys'

const SECOND = 1_000
const MINUTE = 60 * SECOND
const HOUR = 60 * MINUTE

/** Several changes at once make one push. */
const MERGE_MS = 1_500
/** A score or a period waits this long after the last push… */
const PROMPT_GAP_MS = 10 * SECOND
/** …longer in basketball, where it's every possession. */
const BASKETBALL_GAP_MS = 20 * SECOND
/** A clock, a Play or Fantasy points alone. */
const MINOR_GAP_MS = MINUTE
/** With nothing new, a push moves the stale date on this often. */
const REFRESH_MS = 3 * MINUTE
const STALE_S = 6 * 60
/** A card of Finals only isn't out of date. */
const FINAL_STALE_S = 30 * 60
/** Not refreshed once its large Game has been silent this long. */
const SILENT_MS = 5 * MINUTE

/** A start the phone hasn't answered by now is given up on. */
const ANSWER_MS = 3 * MINUTE
const START_GAP_MS = 30 * MINUTE
const STARTS_A_DAY = 4
/** A card asked for this lately is the answer to another tap. */
const SAME_TAP_MS = 30 * SECOND
/** Cards the app may ask for in an hour, so one that's stuck can't loop. */
const SHOWS_AN_HOUR = 10
/** Bytes ActivityKit adds beside a card's state when the app puts it up. */
const SHOWN_BESIDE = 200
/** After this many unanswered in a row, none until the app is heard from. */
const UNANSWERED_MAX = 2
/** Apple clearly refusing a start: once more, this much later. */
const START_RETRY_MS = 2 * MINUTE

/** iOS ends a card at eight hours; a moment from here on renews it… */
const RENEW_FROM_MS = 7.25 * HOUR
/** …and it's renewed by now anyway. */
const RENEW_BY_MS = 7.75 * HOUR
const LIFE_MS = 8 * HOUR
/** A moment sent by a renewal goes to the old card too, unanswered by now. */
const RENEWAL_PROOF_MS = MINUTE

/** Our limits on priority 10 an hour: Apple gives no number. */
const HIGH_AN_HOUR = 15
const HIGH_AN_HOUR_FREQUENT = 40

const HOUSEKEEPING_MS = 10 * MINUTE
/** A moment this old is no longer worth an Alert. */
const MOMENT_FRESH_MS = 10 * MINUTE
const FORGET_MS = 18 * HOUR
const DISMISS_AFTER_S = 20 * 60

/** What a LiveGame says after a poll; `stake` null: not theirs any more. */
export interface GameSignal {
  game: CardGame
  rev: number
  stake: CardStakeIn | null
}

/** An Alert for one of the Viewer's phones, for the card or not. */
export interface CardMoment {
  /** The same Alert always has the same id: it's delivered once. */
  id: string
  /** The Games it's about. */
  gameIds: Array<string>
  endpoint: string
  message: PushMessage
}

interface Card {
  id: string
  startedAt: number
  /** The proof it's up. */
  updateToken: string | null
  confirmedAt: number | null
  /** The app's build that sent its token last. Not on an older card. */
  build?: string | null
  /** Nobody answered its start in time (a late answer still counts). */
  gaveUp: boolean
  /** Its last push: when, and what it said. */
  sentAt: number
  sent: Pick<View, 'state' | 'prompt' | 'minor' | 'scores'> &
    // Not on a card from before Legs.
    Partial<Pick<View, 'legs'>>
  /** When Apple last took an update for it: how long a swipe went unseen. */
  takenAt: number | null
  /** Every Game it has held. */
  held: Array<string>
  /** A renewal's: the moment its start carried, until it's proven. */
  carried: CardMoment | null
  /** The app asked for it and puts it up itself: no start was sent. */
  asked?: boolean
}

interface Phone extends RegisteredPhone {
  registered: boolean
  card: Card | null
  /** A renewal waiting for its token; `card` is still the one that's up. */
  next: Card | null
  /** Games no new card is started for, and until when. */
  held: Record<string, number>
  /** The contract revision its app draws, once it has said. */
  revision?: number
  /** Games whose card an app update took, and until when: once each. */
  lost?: Record<string, number>
  starts: Array<number>
  /** When the app asked for a card itself, in the last hour. */
  shows?: Array<number>
  unanswered: number
  /** A refused start's one more try. */
  retryAt: number | null
  retried: boolean
  /** The last `timestamp`: Apple shows the newest, in whole seconds. */
  stamp: number
  /** Priority 10 pushes in the last hour. */
  high: Array<number>
  large: Large | null
  moment: Moment | null
  /** Apple refused an update: wait. */
  waitUntil: number
  refusals: number
}

/** What the app hears about the card it should have up. */
export interface CurrentCard {
  cardId: string | null
  timestamp: number | null
  state: CardState | null
  /** Their Games a `show` would put on a card now. */
  canShow: Array<string>
}

interface Saved {
  games: Record<string, KeptGame>
  phones: Record<string, Phone>
  /** Alerts handed over, by id and phone: `done` once one was sent. */
  moments: Record<string, { at: number; done: boolean }>
  checkedAt: number
  stakes: { gameId: string; at: number; lines: Array<CardStake> } | null
}

const STATE_KEY = 'state'
const VIEWER_KEY = 'viewerId'

/** A card nobody has answered for yet. */
const newCard = (id: string, view: View, now: number): Card => ({
  id,
  startedAt: now,
  updateToken: null,
  confirmedAt: null,
  gaveUp: false,
  sentAt: now,
  sent: said(view),
  takenAt: null,
  held: Object.keys(view.scores),
  carried: null,
})

function currentOf(s: Saved, p: Phone | undefined): CurrentCard {
  const card = p?.card
  return {
    cardId: card?.id ?? null,
    timestamp: card ? p.stamp : null,
    state: card?.sent.state ?? null,
    canShow: p?.registered
      ? Object.values(s.games)
          .filter(isOn)
          .map((k) => k.game.id)
      : [],
  }
}

const isBasketball = (league: string) => /^(?:nba|cbb)$/i.test(league)

export class LiveCard extends DurableObject<CloudflareEnv> {
  constructor(ctx: DurableObjectState, env: CloudflareEnv) {
    super(ctx, env)
    registerSealing(env)
  }

  private saved: Promise<Saved> | null = null
  private running: Promise<unknown> = Promise.resolve()
  /** Their account was deleted: nothing is sent or kept again. */
  private forgotten = false

  // ── What others tell it ────────────────────────────────────────────────

  /** A Game's facts. Kept and answered at once; the alarm sends. */
  async game(viewerId: string, signal: GameSignal): Promise<void> {
    if (this.forgotten) return
    const s = await this.load(viewerId)
    const { game, rev, stake } = signal
    const before = s.games[game.id] as KeptGame | undefined
    if (before && rev <= before.rev) return
    if (!stake || game.status === 'postponed') {
      if (!before) return
      delete s.games[game.id]
    } else {
      // One that's over when first heard of isn't put on a card.
      if (!before && game.status === 'final') return
      const now = Date.now()
      const away = before && game.away.score > before.game.away.score
      const home = before && game.home.score > before.game.home.score
      s.games[game.id] = {
        game,
        stake,
        rev,
        heardAt: now,
        finalAt: game.status === 'final' ? (before?.finalAt ?? now) : null,
        scored:
          away !== home && (away || home)
            ? { side: away ? 'away' : 'home', at: now }
            : (before?.scored ?? null),
        textAt: before && before.game.text === game.text ? before.textAt : now,
      }
    }
    await this.save(s)
    await this.wakeBy(Date.now() + MERGE_MS)
  }

  /**
   * An Alert for one of its phones: light the card if it's up and shows the
   * Game, else send the ordinary Alert. Once per id, however often asked.
   */
  moment(viewerId: string, m: CardMoment): Promise<PushResult> {
    return this.exclusive(async () => {
      if (this.forgotten) return 'sent'
      const s = await this.load(viewerId)
      const now = Date.now()
      const key = `${m.id}|${await digest(m.endpoint)}`
      const seen = s.moments[key] as Saved['moments'][string] | undefined
      if (seen?.done) return 'sent'
      s.moments[key] = { at: seen?.at ?? now, done: false }
      await this.save(s)
      let route = 'alert'
      let result: PushResult
      // Begun before and never finished: whether the card lit is unknown,
      // so it goes as an Alert, while it's still news.
      if (seen && now - seen.at > MOMENT_FRESH_MS) result = 'sent'
      else if (!seen && (await this.light(s, viewerId, m))) {
        route = 'card'
        result = 'sent'
      } else result = await this.ordinary(m)
      if (result === 'sent') s.moments[key].done = true
      else delete s.moments[key]
      await this.save(s)
      log('moment', { route, result, again: Boolean(seen) })
      return result
    })
  }

  /** The app sent a card's update token. False: not a card we want up. */
  confirm(
    viewerId: string,
    tokenId: string,
    cardId: string,
    updateToken: string,
    build: string | null = null,
  ): Promise<boolean> {
    return this.exclusive(async () => {
      const s = await this.load(viewerId)
      const p = s.phones[tokenId] as Phone | undefined
      if (!p) return false
      const now = Date.now()
      p.unanswered = 0
      const card = p.next?.id === cardId ? p.next : p.card
      if (card?.id !== cardId) return false
      const first = card.confirmedAt === null
      card.updateToken = updateToken
      card.build = build
      if (first) {
        card.confirmedAt = now
        card.gaveUp = false
        for (const id of card.held) delete p.held[id]
        log('confirmed', {
          card: short(card),
          secondsAfterStart: since(card.startedAt, now),
        })
      } else log('token-changed', { card: short(card) })
      if (card === p.next) {
        const old = p.card
        card.carried = null
        p.card = card
        p.next = null
        if (old) await this.end(p, old, 'renewed', now)
      }
      await this.save(s)
      await this.wakeBy(now)
      return true
    })
  }

  /**
   * The app says a card is gone: swiped away, or ended. Installing an update
   * takes the card down too, and then the new build says the same. A card
   * that's still up has its token sent by the new build first, so one gone
   * without that was lost, not swiped: its Games may have one more.
   */
  removed(
    viewerId: string,
    tokenId: string,
    cardId: string,
    reason: 'dismissed' | 'ended',
    build: string | null = null,
  ): Promise<void> {
    return this.exclusive(async () => {
      const s = await this.load(viewerId)
      const p = s.phones[tokenId] as Phone | undefined
      if (!p) return
      p.unanswered = 0
      const card =
        p.card?.id === cardId ? p.card : p.next?.id === cardId ? p.next : null
      const lost = Boolean(card?.build && build && card.build !== build)
      // Said even of a card already gone: it dates the swipe for the log.
      log('app-says-gone', {
        card: cardId.slice(0, 8),
        reason,
        known: Boolean(card),
        updated: lost,
        secondsAfterLastTaken:
          card?.takenAt == null ? null : since(card.takenAt, Date.now()),
      })
      if (card) this.gone(p, card, Date.now(), lost)
      await this.save(s)
      await this.wakeBy(Date.now())
    })
  }

  /** A phone registered, signed out or changed: read them again. */
  phonesChanged(
    viewerId: string,
    tokenId?: string,
    revision?: number,
  ): Promise<void> {
    return this.exclusive(async () => {
      const s = await this.load(viewerId)
      await this.readPhones(s, viewerId)
      if (tokenId && tokenId in s.phones) {
        const p = s.phones[tokenId]
        p.unanswered = 0
        if (revision !== undefined) p.revision = revision
      }
      await this.flush(s, viewerId)
    })
  }

  /**
   * Their account was deleted (docs/adr/0024): take their cards down while
   * the tokens to do it with are still here, then keep nothing.
   */
  forget(): Promise<void> {
    this.forgotten = true
    return this.exclusive(async () => {
      const viewerId = await this.ctx.storage.get<string>(VIEWER_KEY)
      const s = viewerId && (await this.stored(viewerId))
      try {
        for (const p of Object.values(s ? s.phones : {}))
          for (const card of [p.next, p.card])
            if (card) await this.end(p, card, 'off', Date.now())
      } finally {
        await this.ctx.storage.deleteAlarm()
        await this.ctx.storage.deleteAll()
        this.saved = null
      }
    })
  }

  /** The card a phone should have up, for the app to put itself right. */
  async current(viewerId: string, tokenId: string): Promise<CurrentCard> {
    const s = await this.load(viewerId)
    return currentOf(s, s.phones[tokenId] as Phone | undefined)
  }

  /**
   * The Viewer tapped to have the card back: a new one for the app to put up
   * itself, whatever was swiped and however many were started. No push is
   * sent for it, and until its token comes it isn't up: moments stay Alerts.
   * `wait`: asked too often, and for how many seconds.
   */
  show(
    viewerId: string,
    tokenId: string,
    gameId?: string,
  ): Promise<CurrentCard | { wait: number }> {
    return this.exclusive(async () => {
      const s = await this.load(viewerId)
      await this.readPhones(s, viewerId)
      const p = s.phones[tokenId] as Phone | undefined
      const now = Date.now()
      if (!p?.registered) return currentOf(s, undefined)
      // Two taps, or one asked again: one card, even if it's up by now.
      if (p.card?.asked && now - p.card.startedAt < SAME_TAP_MS)
        return currentOf(s, p)
      const live = Object.values(s.games).filter(isOn)
      if (live.length === 0)
        return { cardId: null, timestamp: null, state: null, canShow: [] }
      const shows = (p.shows ?? []).filter((t) => now - t < HOUR)
      if (shows.length >= SHOWS_AN_HOUR)
        return { wait: Math.ceil((shows[0] + HOUR - now) / SECOND) }
      p.shows = [...shows, now]

      // What was up is gone from the phone, or a start still on its way: its
      // token will be refused, and the app ends it.
      const old = [p.next, p.card].filter((c) => c !== null)
      p.card = null
      p.next = null
      for (const { game } of live) {
        delete p.held[game.id]
        delete p.lost?.[game.id]
      }
      p.unanswered = 0
      p.retried = false
      p.retryAt = null
      p.refusals = 0
      p.waitUntil = 0
      if (live.some((k) => k.game.id === gameId))
        p.large = { id: gameId!, since: now, holdUntil: now + MOMENT_HOLDS_MS }
      const view = (await this.view(s, viewerId, p, live, now))!
      const state = fitState(view.state, SHOWN_BESIDE)
      const card: Card = {
        ...newCard(crypto.randomUUID(), view, now),
        asked: true,
      }
      card.sent.state = state
      p.card = card
      p.stamp = Math.max(Math.floor(now / SECOND), p.stamp + 1)
      const answer = currentOf(s, p)
      // Kept before Apple is asked anything: dying there leaves one card.
      await this.save(s)
      for (const c of old) {
        // A moment its start carried may never have been seen.
        if (c.carried) await this.ordinary(c.carried)
        await this.end(p, c, 'replaced', Date.now())
      }
      await this.save(s)
      await this.wakeBy(now + ANSWER_MS)
      log('shown', {
        card: short(card),
        games: view.state.games.length,
        chosen: view.state.games[0].id === gameId,
        replaced: old.length,
      })
      return answer
    })
  }

  async alarm(): Promise<void> {
    const viewerId = await this.ctx.storage.get<string>(VIEWER_KEY)
    if (!viewerId) return
    await this.exclusive(async () => {
      if (this.forgotten) return
      const s = await this.load(viewerId)
      try {
        await this.flush(s, viewerId)
      } catch (error) {
        await reportError(this.env, 'live-card', error, { viewerId })
        await this.wakeBy(Date.now() + MINUTE)
      }
    })
  }

  // ── Sending ────────────────────────────────────────────────────────────

  /** Bring every phone's card up to date, and wake for what's next. */
  private async flush(s: Saved, viewerId: string): Promise<void> {
    const db = dbFromD1(this.env.DB)
    const allowed = (await cardsOn(db))(viewerId)
    if (Date.now() - s.checkedAt >= HOUSEKEEPING_MS) {
      await this.readPhones(s, viewerId)
      await this.checkGames(s)
      s.checkedAt = Date.now()
    }
    const wakes: Array<number> = []
    for (const [tokenId, p] of Object.entries(s.phones)) {
      if (allowed && p.registered) {
        wakes.push(...(await this.step(s, viewerId, p)))
        continue
      }
      // Switched off, signed out or its Alerts turned off.
      for (const card of [p.next, p.card])
        if (card) await this.end(p, card, allowed ? 'phone' : 'off', Date.now())
      p.card = null
      p.next = null
      if (!p.registered) delete s.phones[tokenId]
    }
    this.tidy(s)
    // No phone left, so nothing to remember; nor who it was for.
    if (Object.keys(s.phones).length === 0) {
      await this.ctx.storage.deleteAll()
      this.saved = null
      return
    }
    await this.save(s)
    const now = Date.now()
    const busy = Object.values(s.phones).some((p) => p.card || p.next)
    if (busy || Object.keys(s.games).length > 0)
      wakes.push(s.checkedAt + HOUSEKEEPING_MS)
    if (wakes.length > 0)
      await this.wakeBy(Math.max(now + SECOND, Math.min(...wakes)))
  }

  /** One phone's next push, if one is due. Gives back when to look again. */
  private async step(
    s: Saved,
    viewerId: string,
    p: Phone,
  ): Promise<Array<number>> {
    let now = Date.now()
    const wakes: Array<number> = []
    await this.checkRenewal(s, p, now)
    if (p.next && now - p.next.startedAt >= LIFE_MS) p.next = null

    const card = p.card
    if (card && now - card.startedAt >= LIFE_MS) {
      log('expired', { card: short(card) })
      this.gone(p, card, now)
      return [now]
    }
    if (card && !card.updateToken) {
      if (!card.gaveUp && now - card.startedAt >= ANSWER_MS)
        await this.giveUp(p, card, now)
      if (!card.gaveUp) return [card.startedAt + ANSWER_MS]
    }

    // ── No card up: start one for a Game that hasn't had its chance ─────
    if (!card?.updateToken) {
      const fresh = this.gamesFor(s, p, now).filter(
        (k) => isOn(k) && !(k.game.id in p.held),
      )
      if (fresh.length === 0) {
        p.retryAt = null
        return card ? [card.startedAt + LIFE_MS] : []
      }
      const at = this.mayStart(p, now)
      if (at === null) return []
      if (at > now) return [at]
      const view = await this.view(s, viewerId, p, fresh, now)
      if (!view) return []
      const { away, home } = view.state.games[0]
      const words = { title: `${away.abbr} @ ${home.abbr}`, body: 'Live' }
      const { started, answer } = await this.start(p, view, words, now)
      if (started) {
        p.card = started
        p.next = null
        p.retried = false
        p.retryAt = null
        return [now + ANSWER_MS]
      }
      if (answer.outcome === 'dead') return []
      if (!p.retried) {
        p.retried = true
        p.retryAt = now + START_RETRY_MS
        return [p.retryAt]
      }
      // Twice refused: these Games had their chance.
      p.retried = false
      p.retryAt = null
      this.hold(p, Object.keys(view.scores), now)
      await this.report('start refused', answer)
      return []
    }

    // ── A card is up ────────────────────────────────────────────────────
    const kept = this.gamesFor(s, p, now)
    const view = await this.view(s, viewerId, p, kept, now)
    now = Date.now()
    if (!view) {
      await this.end(p, card, 'over', now)
      p.card = null
      return [now]
    }
    const age = now - card.startedAt
    if (view.on && !p.next && age >= RENEW_BY_MS && this.mayRenew(p, now)) {
      const { away, home } = view.state.games[0]
      const words = { title: `${away.abbr} @ ${home.abbr}`, body: 'Live' }
      p.next = (await this.start(p, view, words, now, true)).started
      // Refused: the old one runs out, and Alerts take over.
      if (!p.next) p.starts.push(now)
    }
    if (p.next) wakes.push(p.next.startedAt + RENEWAL_PROOF_MS)
    wakes.push(
      card.startedAt + LIFE_MS,
      ...(view.on && age < RENEW_BY_MS ? [card.startedAt + RENEW_BY_MS] : []),
      ...kept.flatMap((k) =>
        k.finalAt === null
          ? []
          : // Nothing more is heard of a Final, but Kalshi settles its Legs.
            [k.finalAt + FINAL_STAYS_MS, now + MINOR_GAP_MS],
      ),
    )
    if (now < p.waitUntil) return [...wakes, p.waitUntil]

    const changed = Object.keys(view.scores).filter(
      (id) => view.scores[id] !== card.sent.scores[id],
    )
    const league = (id: string) =>
      view.state.games.find((g) => g.id === id)!.league
    const fast = changed.some((id) => !isBasketball(league(id)))
    // A Leg hit or missed is news like a score; one is never basketball's
    // every possession.
    const leg = view.legs !== (card.sent.legs ?? '[]')
    let due: number | null = null
    if (view.prompt !== card.sent.prompt) {
      const slow =
        !leg &&
        changed.length > 0 &&
        changed.every((id) => isBasketball(league(id)))
      due = card.sentAt + (slow ? BASKETBALL_GAP_MS : PROMPT_GAP_MS)
    } else if (view.minor !== card.sent.minor) due = card.sentAt + MINOR_GAP_MS
    else if (view.on) {
      const large = s.games[view.state.games[0].id] as KeptGame | undefined
      if (large && now - large.heardAt < SILENT_MS)
        due = card.sentAt + REFRESH_MS
    }
    // The orange goes a minute after the score.
    for (const k of kept)
      if (k.scored && now - k.scored.at < SCORED_MS)
        wakes.push(k.scored.at + SCORED_MS)
    if (due === null) return wakes
    if (due > now) return [...wakes, due]

    const high =
      (fast || leg) && this.highLately(p, now) < this.highLimit(p) / 2
    const answer = await this.update(p, card, view, high ? 10 : 5, null)
    if (answer.outcome === 'taken') return [...wakes, now + REFRESH_MS]
    return answer.outcome === 'dead' ? [now] : [...wakes, p.waitUntil]
  }

  /**
   * Light the card with a moment. True: Apple took it for a card that was
   * up. Anything else, and the caller sends the ordinary Alert.
   */
  private async light(
    s: Saved,
    viewerId: string,
    m: CardMoment,
  ): Promise<boolean> {
    if (!(await cardsOn(dbFromD1(this.env.DB)))(viewerId)) return false
    const p = Object.values(s.phones).find(
      (x) => x.registered && x.endpoint === m.endpoint,
    )
    if (!p) {
      // Registered since, or its device token changed: for next time.
      s.checkedAt = 0
      await this.wakeBy(Date.now())
      return false
    }
    const card = p.card
    const now = Date.now()
    if (!card?.updateToken || now < p.waitUntil) return false
    if (now - card.startedAt >= LIFE_MS) return false
    const gameId = m.gameIds.find((id) => id in card.sent.scores)
    if (!gameId || !(gameId in s.games)) return false
    if (this.highLately(p, now) >= this.highLimit(p)) {
      log('over-budget', { card: short(card) })
      return false
    }
    const words = cardWords(m.message)
    const before = { moment: p.moment, large: p.large }
    p.moment = { gameId, line: words.line, at: now }
    p.large = { id: gameId, since: now, holdUntil: now + MOMENT_HOLDS_MS }
    const kept = this.gamesFor(s, p, now)
    const view = await this.view(s, viewerId, p, kept, now)
    if (view && view.state.games[0].id === gameId) {
      // Near its eight hours: this moment is the new card's start, rather
      // than a buzz of its own later. Its proof is checkRenewal's.
      if (
        now - card.startedAt >= RENEW_FROM_MS &&
        !p.next &&
        this.mayRenew(p, now)
      ) {
        const alert = { ...words, sound: true }
        const { started } = await this.start(p, view, alert, now, true)
        if (started) {
          p.next = { ...started, carried: m }
          await this.wakeBy(now + RENEWAL_PROOF_MS)
          return true
        }
        p.starts.push(now)
      }
      const answer = await this.update(p, card, view, 10, words)
      if (answer.outcome === 'taken') {
        await this.wakeBy(now + MINOR_GAP_MS)
        this.afterLit()
        return true
      }
      if (answer.outcome === 'dead') await this.wakeBy(Date.now())
    }
    p.moment = before.moment
    p.large = before.large
    return false
  }

  /**
   * Where the "silent check" goes, if the phone test finds Apple goes on
   * taking pushes for a swiped card (the contract, "After a swipe"): a
   * background push that wakes the app to look for its card, and the
   * ordinary Alert if it says it's gone. Not built until that's measured.
   */
  private afterLit(): void {}

  /** A renewal's proof: its moment again, or giving up on it. */
  private async checkRenewal(s: Saved, p: Phone, now: number): Promise<void> {
    const next = p.next
    if (!next) return
    if (next.carried && now - next.startedAt >= RENEWAL_PROOF_MS) {
      const m = next.carried
      next.carried = null
      await this.save(s)
      const card = p.card
      const view = buildView(
        this.gamesFor(s, p, now),
        p.large,
        p.moment,
        forRevision(s.stakes?.lines ?? [], p.revision),
        now,
      )
      const lit =
        card?.updateToken &&
        view &&
        (await this.update(p, card, view, 10, cardWords(m.message))).outcome ===
          'taken'
      if (!lit) await this.ordinary(m)
      log('renewal-unproven', {
        card: short(next),
        route: lit ? 'card' : 'alert',
      })
    }
    if (!next.gaveUp && now - next.startedAt >= ANSWER_MS)
      await this.giveUp(p, next, now)
  }

  /** The ordinary Alert, through Apple as it always went. */
  private async ordinary(m: CardMoment): Promise<PushResult> {
    const phone = phoneOf(m.endpoint)
    const sender = alertSenders(this.env)?.phone
    if (!phone || !sender) return 'failed'
    const failures = new PushFailures()
    let result: PushResult
    try {
      result = await sendApns(phone, m.message, sender, {
        onFailed: failures.note,
      })
    } catch {
      failures.noteThrown('api.push.apple.com')
      result = 'failed'
    }
    if (result === 'gone')
      await forgetDevices(dbFromD1(this.env.DB), [m.endpoint])
    await failures.report(this.env, 'live-card')
    return result
  }

  private async start(
    p: Phone,
    view: View,
    alert: Pick<CardWords, 'title' | 'body'> & { sound?: boolean },
    now: number,
    renewal = false,
  ): Promise<{ started: Card | null; answer: CardAnswer }> {
    // A card that never answered may be up after all: the app ends it, for
    // its id isn't the current one.
    const id = crypto.randomUUID()
    // Counted first: an object that dies here mustn't start another at once.
    p.starts.push(now)
    await this.save(await this.saved!)
    const { sound, title, body } = alert
    const answer = await this.push(p, p.startToken, view.state, {
      priority: 10,
      ttlSeconds: 5 * 60,
      aps: {
        event: 'start',
        'attributes-type': ATTRIBUTES_TYPE,
        attributes: { cardId: id },
        'stale-date': staleDate(view, now),
        alert: { title, body, ...(sound && { sound: 'default' }) },
        ...(p.ios >= 18 && { 'input-push-token': 1 }),
      },
    })
    log('start', {
      card: id.slice(0, 8),
      renewal,
      games: view.state.games.length,
      ...described(answer),
    })
    if (answer.outcome === 'dead' || answer.outcome === 'refused')
      p.starts.pop()
    if (answer.outcome === 'dead') {
      // The app registers again when it's next opened.
      await dbFromD1(this.env.DB)
        .delete(liveActivityPhones)
        .where(eq(liveActivityPhones.startToken, p.startToken))
      p.registered = false
      return { started: null, answer }
    }
    if (answer.outcome === 'refused') return { started: null, answer }
    return {
      answer,
      started: newCard(id, view, now),
    }
  }

  private async update(
    p: Phone,
    card: Card,
    view: View,
    priority: 5 | 10,
    alert: CardWords | null,
  ): Promise<CardAnswer> {
    const now = Date.now()
    const answer = await this.push(p, card.updateToken!, view.state, {
      priority,
      ttlSeconds: alert ? 10 * 60 : 60,
      aps: {
        event: 'update',
        'stale-date': staleDate(view, now),
        ...(alert && {
          alert: { title: alert.title, body: alert.body, sound: 'default' },
        }),
      },
    })
    log('update', {
      card: short(card),
      priority,
      moment: Boolean(alert),
      secondsAfterLastTaken:
        card.takenAt === null ? null : since(card.takenAt, now),
      ...described(answer),
    })
    if (answer.outcome === 'taken') {
      card.takenAt = now
      card.sentAt = now
      card.sent = said(view)
      card.held = [...new Set([...card.held, ...Object.keys(view.scores)])]
      p.refusals = 0
      p.waitUntil = 0
    } else if (answer.outcome === 'dead') this.gone(p, card, now)
    else {
      // The same again soon, less and less often.
      p.refusals++
      p.waitUntil =
        now + Math.min(5 * MINUTE, 15 * SECOND * 2 ** (p.refusals - 1))
      if (p.refusals === 3) await this.report('updates refused', answer)
    }
    return answer
  }

  /** Take a card down; one that never sent its token can't be told. */
  private async end(
    p: Phone,
    card: Card,
    why: 'over' | 'off' | 'phone' | 'renewed' | 'replaced',
    now: number,
  ): Promise<void> {
    if (why === 'over') this.hold(p, card.held, now)
    if (!card.updateToken) {
      log('end', { card: short(card), why, outcome: 'no token' })
      return
    }
    const seconds = Math.floor(now / SECOND)
    const answer = await this.push(p, card.updateToken, card.sent.state, {
      priority: 10,
      ttlSeconds: 60 * 60,
      aps: {
        event: 'end',
        // Finals can stay a while; anything else is no longer true.
        'dismissal-date':
          why === 'over' &&
          card.sent.state.games.every((g) => g.state === 'final')
            ? seconds + DISMISS_AFTER_S
            : 1,
      },
    })
    log('end', { card: short(card), why, ...described(answer) })
  }

  private async push(
    p: Phone,
    token: string,
    state: CardState,
    {
      priority,
      ttlSeconds,
      aps,
    }: { priority: 5 | 10; ttlSeconds: number; aps: Record<string, unknown> },
  ): Promise<CardAnswer> {
    const sender = alertSenders(this.env)?.phone
    if (!sender) return { outcome: 'refused', status: 0, reason: 'no key' }
    const now = Date.now()
    // Apple shows the newest `timestamp`, and may reorder: always later.
    p.stamp = Math.max(Math.floor(now / SECOND), p.stamp + 1)
    const rest = { timestamp: p.stamp, ...aps }
    const room = new TextEncoder().encode(
      JSON.stringify({ aps: { ...rest, 'content-state': null } }),
    ).length
    if (priority === 10) p.high = [...p.high, now]
    return pushCard(
      {
        environment: p.environment,
        token,
        priority,
        ttlSeconds,
        aps: { ...rest, 'content-state': fitState(state, room) },
      },
      sender,
    )
  }

  // ── What it knows ──────────────────────────────────────────────────────

  /** The Games for this phone's card: its own, or none once all have left. */
  private gamesFor(s: Saved, p: Phone, now: number): Array<KeptGame> {
    return Object.values(s.games).filter(
      (k) =>
        !hasLeft(k, now) &&
        (!(k.game.id in p.held) || p.card?.held.includes(k.game.id)),
    )
  }

  private async view(
    s: Saved,
    viewerId: string,
    p: Phone,
    kept: ReadonlyArray<KeptGame>,
    now: number,
  ): Promise<View | null> {
    p.large = chooseLarge(p.large, kept, now)
    const large = p.large && (s.games[p.large.id] as KeptGame | undefined)
    if (!large) return null
    if (
      s.stakes?.gameId !== large.game.id ||
      large.heardAt > s.stakes.at ||
      now - s.stakes.at >= MINOR_GAP_MS
    ) {
      const lines = await readStakes(dbFromD1(this.env.DB), viewerId, {
        id: large.game.id,
        teamIds: [large.game.away.id, large.game.home.id],
        league: large.game.league,
      }).catch((error: unknown) => {
        console.warn('[live-card] stakes unread', safeMessage(error))
        // The same Game's last ones, or none.
        return s.stakes?.gameId === large.game.id ? s.stakes.lines : []
      })
      s.stakes = { gameId: large.game.id, at: now, lines }
    }
    const stakes = forRevision(s.stakes.lines, p.revision)
    return buildView(kept, p.large, p.moment, stakes, now)
  }

  /** When a start may go: now, later, or null for not today. */
  private mayStart(p: Phone, now: number): number | null {
    const today = p.starts.filter((t) => now - t < 24 * HOUR)
    if (p.unanswered >= UNANSWERED_MAX || today.length >= STARTS_A_DAY)
      return null
    if (p.retryAt !== null) return p.retryAt
    return Math.max(now, (today.at(-1) ?? 0) + START_GAP_MS)
  }

  /** A renewal follows its card by hours: only the day's limit holds it. */
  private mayRenew(p: Phone, now: number): boolean {
    const last = p.starts.at(-1) ?? 0
    return (
      p.starts.filter((t) => now - t < 24 * HOUR).length < STARTS_A_DAY &&
      p.unanswered < UNANSWERED_MAX &&
      now - last >= START_GAP_MS
    )
  }

  private highLately(p: Phone, now: number): number {
    p.high = p.high.filter((t) => now - t < HOUR)
    return p.high.length
  }

  private highLimit(p: Phone): number {
    return p.frequentUpdates ? HIGH_AN_HOUR_FREQUENT : HIGH_AN_HOUR
  }

  /** No new card for these Games: they've had theirs. */
  private hold(p: Phone, gameIds: ReadonlyArray<string>, now: number): void {
    for (const id of gameIds) p.held[id] = now + FORGET_MS
  }

  /** A card is off the phone: swiped, expired, dead to Apple or lost. */
  private gone(p: Phone, card: Card, now: number, lost = false): void {
    const again = p.lost ?? {}
    this.hold(
      p,
      card.held.filter((id) => !lost || id in again),
      now,
    )
    if (lost)
      p.lost = {
        ...Object.fromEntries(card.held.map((id) => [id, now + FORGET_MS])),
        ...again,
      }
    if (p.next?.id === card.id) p.next = null
    if (p.card?.id === card.id) p.card = null
    p.moment = null
  }

  private async giveUp(p: Phone, card: Card, now: number): Promise<void> {
    card.gaveUp = true
    if (p.card === card) this.hold(p, card.held, now)
    if (card.asked) {
      // The app is there, so this says nothing about starts.
      log('unanswered', { card: short(card), asked: true })
      return
    }
    p.unanswered++
    log('unanswered', { card: short(card), inARow: p.unanswered })
    if (p.unanswered === UNANSWERED_MAX)
      await reportError(
        this.env,
        'live-card',
        new Error(
          `The last ${p.unanswered} cards Apple took were never answered by the phone`,
        ),
        {},
        { notify: false },
      )
  }

  private async readPhones(s: Saved, viewerId: string): Promise<void> {
    const rows = await registeredPhones(dbFromD1(this.env.DB), viewerId)
    for (const p of Object.values(s.phones)) p.registered = false
    for (const row of rows) {
      const p = s.phones[row.tokenId] as Phone | undefined
      s.phones[row.tokenId] = {
        card: null,
        next: null,
        held: {},
        starts: [],
        unanswered: 0,
        retryAt: null,
        retried: false,
        stamp: 0,
        high: [],
        large: null,
        moment: null,
        waitUntil: 0,
        refusals: 0,
        ...p,
        ...row,
        registered: true,
      }
    }
  }

  /** Games against D1, in case a LiveGame gave up or its Final was lost. */
  private async checkGames(s: Saved): Promise<void> {
    const ids = Object.values(s.games)
      .filter(isOn)
      .map((k) => k.game.id)
      .slice(0, 90)
    if (ids.length === 0) return
    const rows = await dbFromD1(this.env.DB)
      .select({
        id: games.id,
        status: games.status,
        away: games.awayScore,
        home: games.homeScore,
      })
      .from(games)
      .where(inArray(games.id, ids))
    for (const id of ids) {
      const row = rows.find((r) => r.id === id)
      const k = s.games[id] as KeptGame | undefined
      if (!k) continue
      if (!row || row.status === 'postponed') delete s.games[id]
      else if (row.status === 'final') {
        k.finalAt = Date.now()
        k.game = {
          ...k.game,
          status: 'final',
          away: { ...k.game.away, score: row.away },
          home: { ...k.game.home, score: row.home },
        }
      }
    }
  }

  private tidy(s: Saved): void {
    const now = Date.now()
    for (const [id, k] of Object.entries(s.games))
      if (hasLeft(k, now) || now - k.heardAt > FORGET_MS) delete s.games[id]
    for (const [key, m] of Object.entries(s.moments))
      if (now - m.at > FORGET_MS) delete s.moments[key]
    for (const p of Object.values(s.phones)) {
      for (const [id, until] of Object.entries(p.held))
        if (until < now) delete p.held[id]
      for (const [id, until] of Object.entries(p.lost ?? {}))
        if (until < now) delete p.lost![id]
      p.starts = p.starts.filter((t) => now - t < 24 * HOUR)
    }
    if (Object.keys(s.phones).length === 0) s.games = {}
  }

  private report(what: string, answer: CardAnswer): Promise<void> {
    return reportError(
      this.env,
      'live-card',
      new Error(
        `${what}: ${'status' in answer ? answer.status : ''} ${'reason' in answer ? answer.reason : ''}`,
      ),
      {},
      { notify: false },
    )
  }

  // ── Its storage and turns ──────────────────────────────────────────────

  /** One copy in memory, changed in place, so nothing overwrites a Game. */
  private load(viewerId: string): Promise<Saved> {
    this.saved ??= (async () => {
      if ((await this.ctx.storage.get<string>(VIEWER_KEY)) !== viewerId)
        await this.ctx.storage.put(VIEWER_KEY, viewerId)
      return (
        (await this.stored(viewerId)) ?? {
          games: {},
          phones: {},
          moments: {},
          checkedAt: 0,
          stakes: null,
        }
      )
    })().catch((error: unknown) => {
      this.saved = null
      throw error
    })
    return this.saved
  }

  /** What a card shows is what somebody has: sealed as their rows are. */
  private async stored(viewerId: string): Promise<Saved | undefined> {
    const s = await sealer(dbFromD1(this.env.DB), viewerId)
    return s.openValue(
      viewerId,
      'live_card',
      await this.ctx.storage.get(STATE_KEY),
    ) as Saved | undefined
  }

  private async save(s: Saved): Promise<void> {
    const viewerId = await this.ctx.storage.get<string>(VIEWER_KEY)
    // Forgotten meanwhile: nothing is kept again.
    if (!viewerId) return
    const seal = await sealer(dbFromD1(this.env.DB), viewerId)
    await this.ctx.storage.put(
      STATE_KEY,
      seal.sealValue(viewerId, 'live_card', s),
    )
  }

  /** One push at a time, in order: input gates don't hold across a fetch. */
  private exclusive<T>(run: () => Promise<T>): Promise<T> {
    const next = this.running.then(run)
    this.running = next.catch(() => undefined)
    return next
  }

  private async wakeBy(at: number): Promise<void> {
    const alarm = await this.ctx.storage.getAlarm()
    if (alarm === null || alarm > at || alarm <= Date.now())
      await this.ctx.storage.setAlarm(at)
  }
}

const staleDate = (view: View, now: number) =>
  Math.floor(now / SECOND) + (view.on ? STALE_S : FINAL_STALE_S)

const said = ({ state, prompt, minor, scores, legs }: View): Card['sent'] => ({
  state,
  legs,
  prompt,
  minor,
  scores,
})

const since = (then: number, now: number) => Math.round((now - then) / SECOND)

const short = (card: Card) => card.id.slice(0, 8)

function described(answer: CardAnswer): Record<string, string | number> {
  return { ...answer }
}

/** An endpoint holds a device token: keep only its fingerprint. */
async function digest(text: string): Promise<string> {
  const hash = await crypto.subtle.digest(
    'SHA-256',
    new TextEncoder().encode(text),
  )
  return [...new Uint8Array(hash).slice(0, 6)]
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('')
}

/** Everything the phone test is read from. Never a token, nor its start. */
function log(
  event: string,
  fields: Record<string, string | number | boolean | null>,
): void {
  console.log('[live-card]', JSON.stringify({ event, ...fields }))
}
