/**
 * The Live Activity's state machine (docs/adr/0014): given what's on now
 * (ranked candidates and their cards) and what was last sent, decide the
 * one Hark request to make, make it, and fold its answer into the state.
 * One request per step keeps pacing simple; `wakeAt` says when to step
 * again. The Durable Object (./LiveActivity) only stores the state, reads
 * the inputs and keeps the alarm. Pure but for the injected client.
 */

import { chooseFocus } from './focus'
import {
  AFTER_END_HOLD_MS,
  DROPPED_AFTER_MS,
  DROPPED_WAIT_MS,
  END_ATTEMPTS,
  FIRST_UPDATE_DELAY_MS,
  IDLE_END_MS,
  MAX_DROP_RESTARTS,
  MIN_START_GAP_MS,
  QUICK_END_MS,
  RENEW_BEFORE_EXPIRY_MS,
  failureBackoff,
  noDeviceBackoff,
  quickEndBackoff,
  sendAfter,
  undeliveredBackoff,
  windowRoom,
} from './pacing'
import { testCard } from './format'
import type { Card } from './format'
import type { Candidate, FocusKey, FocusSettings } from './focus'
import type {
  ActivityContent,
  EndRequest,
  HarkClient,
  HarkResult,
  HarkStyle,
  UpdateRequest,
} from './hark'
import { hash } from '@/lib/live/diff'

const MINUTE = 60_000
/** Hark's longest life for an activity. */
export const EXPIRES_IN_SECONDS = 8 * 60 * 60
/** Past this without an update iOS dims the card as possibly out of date. */
export const STALE_AFTER_SECONDS = 30 * 60
/** A test card stays up this long when nothing real takes over. */
export const TEST_SHOWS_MS = 2 * MINUTE
/** An ended thing isn't shown again for this long. */
const ENDED_FORGET_MS = 12 * 60 * MINUTE
/** Another integration holds the phone's slot: look again this often. */
export const BLOCKED_RETRY_MS = 5 * MINUTE
/** Hark refused the payload or the webhook: don't hammer it. */
const REFUSED_RETRY_MS = 10 * MINUTE
const UNKNOWN_WEBHOOK_RETRY_MS = 30 * MINUTE

export interface ActivitySettings extends FocusSettings {
  style: HarkStyle
}

export interface ActivityState {
  /** The card on the phone, as far as we know. */
  activity: {
    id: string
    startedAt: number
    expiresAt: number
    /** Showing the settings screen's test card. */
    test: boolean
    /** A device took its start (false: `accepted: 0`; unset: unknown). */
    accepted?: boolean
    /** An update has reached a device since it started. */
    proven?: boolean
  } | null
  focus: { key: FocusKey; since: number; rank: number } | null
  /** What the card says now (null: unknown, send it all). */
  sent: ActivityContent | null
  sentMajor: string | null
  sentMinor: string | null
  lastSentAt: number
  lastStartAt: number
  lastEndAt: number
  /** Our requests in the last minute. */
  window: Array<number>
  backoffUntil: number
  failures: number
  /** Successful writes so far: part of each Idempotency-Key. */
  ops: number
  /** The owner asked for this (settings, test): a start may take the slot. */
  deliberate: boolean
  /**
   * Updates or ends Hark stored but delivered to no device (`accepted: 0`)
   * in a row, and since when: the iPhone has no update token yet, or iOS
   * dropped the start. The content stays pending and is retried.
   */
  undelivered: number
  undeliveredSince: number | null
  /** Restarts for a dropped start since an update last landed. */
  drops: number
  /** The next start replaces (our own dropped card holds the key). */
  replaceNext: boolean
  /** Starts in a row no iPhone took (`accepted: 0`). */
  noDevice: number
  /** Cards in a row that ended before an update reached them. */
  quickEnds: number
  /** No start (but a deliberate one) before this (ms). */
  startNotBefore: number
  /** Nothing to show since (ms). */
  idleSince: number | null
  /** Things already ended (a Final), by key, with when. */
  ended: Record<FocusKey, number>
  /** For the settings screen. */
  status: string
  lastError: { at: number; message: string } | null
}

export const INITIAL_STATE: ActivityState = {
  activity: null,
  focus: null,
  sent: null,
  sentMajor: null,
  sentMinor: null,
  lastSentAt: 0,
  lastStartAt: 0,
  lastEndAt: 0,
  window: [],
  backoffUntil: 0,
  failures: 0,
  ops: 0,
  deliberate: false,
  undelivered: 0,
  undeliveredSince: null,
  drops: 0,
  replaceNext: false,
  noDevice: 0,
  quickEnds: 0,
  startNotBefore: 0,
  idleSince: null,
  ended: {},
  status: 'Idle',
  lastError: null,
}

/** One line of the activity's log (nothing secret in it). */
export interface LogEvent {
  event: string
  [field: string]: string | number | boolean | null
}

export interface StepResult {
  state: ActivityState
  /** When to step again; null: only when something changes. */
  wakeAt: number | null
  log: Array<LogEvent>
}

/** The activity's stable key: one per Viewer. */
export function activityKey(viewerId: string): string {
  return `sportsline-${viewerId}`.slice(0, 100)
}

/** Only the fields that changed (null clears `detail` and `progress`). */
export function changedFields(
  before: ActivityContent | null,
  after: ActivityContent,
): UpdateRequest {
  if (!before) return { ...after }
  const out: UpdateRequest = {}
  for (const k of Object.keys(after) as Array<keyof ActivityContent>)
    if (before[k] !== after[k]) (out as Record<string, unknown>)[k] = after[k]
  return out
}

function idem(op: string, state: ActivityState, target: string, body: unknown) {
  // `undelivered` is in it: a retry after `accepted: 0` must be a new
  // request, or Hark would replay the stored, undelivered answer.
  return `sl-${op}-${hash(target)}-${state.ops}-${state.undelivered}-${hash(JSON.stringify(body))}`
}

interface Ctx {
  viewerId: string
  client: HarkClient
  now: number
  log: Array<LogEvent>
}

/**
 * Fold a failed answer into the state. Returns when to try again.
 * `op` decides what a 404/409 means.
 */
function failed(
  s: ActivityState,
  r: Extract<HarkResult, { ok: false }>,
  op: 'start' | 'update' | 'end',
  ctx: Ctx,
): number {
  const { now } = ctx
  s.lastError = {
    at: now,
    message:
      `${op}: ${r.status || 'network'} ${r.code ?? ''} ${r.error}`.trim(),
  }
  ctx.log.push({ event: 'hark-error', op, status: r.status, code: r.code })
  if (r.status === 429) {
    s.backoffUntil = now + (r.retryAfterMs ?? MINUTE)
    s.status = 'Rate limited by Hark; waiting'
    return s.backoffUntil
  }
  if (r.status === 404 && /unknown webhook/i.test(r.error)) {
    s.backoffUntil = now + UNKNOWN_WEBHOOK_RETRY_MS
    s.status = 'Hark doesn’t recognise the webhook (rotated?)'
    return s.backoffUntil
  }
  if (op === 'start' && r.status === 409) {
    if (r.code === 'ACTIVE_ACTIVITY_CONFLICT' && r.activityId) {
      // Ours, still live (we lost track of it): adopt and repaint it.
      s.activity = {
        id: r.activityId,
        // Already on the phone a while: no first-update hold.
        startedAt: now - FIRST_UPDATE_DELAY_MS,
        expiresAt: now + EXPIRES_IN_SECONDS * 1000,
        test: false,
        accepted: true,
        proven: true,
      }
      s.sent = null
      s.sentMajor = null
      s.failures = 0
      s.status = 'Picked up the activity already on the phone'
      ctx.log.push({ event: 'adopted', activityId: r.activityId })
      return now
    }
    // Another integration's card holds the slot; auto never displaces it.
    s.backoffUntil = now + BLOCKED_RETRY_MS
    s.status = 'Another Live Activity is on the phone; waiting for it'
    return s.backoffUntil
  }
  if (
    (op === 'update' || op === 'end') &&
    (r.status === 409 || r.status === 404)
  ) {
    if (r.status === 409 && /sequence/i.test(r.error)) {
      // Not ended: Hark's state moved on (we send no ifSequence, so this
      // shouldn't happen). Repaint the whole card after a short wait.
      ctx.log.push({ event: 'sequence-conflict', op })
      s.sent = null
      s.sentMajor = null
      s.sentMinor = null
      s.failures += 1
      s.backoffUntil = now + failureBackoff(s.failures)
      s.status = 'Repainting the card after Hark’s conflict'
      return s.backoffUntil
    }
    if (r.status === 409 && /idempotency/i.test(r.error)) {
      // Our key named another body: move to a fresh key and try again.
      ctx.log.push({ event: 'idempotency-conflict', op })
      s.ops += 1
      s.failures += 1
      s.backoffUntil = now + failureBackoff(s.failures)
      s.status = 'Retrying after Hark’s conflict'
      return s.backoffUntil
    }
    return terminal(s, op, ctx)
  }
  if (r.status >= 400 && r.status < 500) {
    s.backoffUntil = now + REFUSED_RETRY_MS
    s.status = 'Hark refused a request; trying again later'
    return s.backoffUntil
  }
  // 5xx, network, timeout: back off, doubling.
  s.failures += 1
  s.backoffUntil = now + failureBackoff(s.failures)
  s.status = 'Hark unreachable; retrying'
  return s.backoffUntil
}

/**
 * Ended or expired on Hark's side (409 terminal, or 404): forget it; a
 * fresh start follows. How soon depends on how the card ended, since every
 * start alerts the phone. One no iPhone ever took (Hark ends those at once)
 * waits noDeviceBackoff. One that ended before an update reached it, soon
 * after its start, counts as a quick end and waits quickEndBackoff. Any
 * other (it lived; the owner swiped it away, it expired) waits the start
 * gap, as before. `failures` is left alone: this isn't a success.
 */
function terminal(s: ActivityState, op: 'update' | 'end', ctx: Ctx): number {
  const { now } = ctx
  const card = s.activity
  ctx.log.push({ event: 'terminal', op })
  s.activity = null
  s.sent = null
  s.sentMajor = null
  s.sentMinor = null
  if (op === 'end') {
    s.status = 'Ended'
    return Math.max(now, s.lastStartAt + MIN_START_GAP_MS)
  }
  let wait = MIN_START_GAP_MS
  if (card?.accepted === false) {
    wait = noDeviceBackoff(s.noDevice)
    s.status = `No iPhone took the Live Activity; starting again in ${minutes(wait)}`
    ctx.log.push({ event: 'no-device', starts: s.noDevice })
  } else if (
    card &&
    card.proven !== true &&
    now - card.startedAt < QUICK_END_MS
  ) {
    s.quickEnds += 1
    wait = quickEndBackoff(s.quickEnds)
    s.status =
      s.quickEnds > 1
        ? `The card keeps ending right after it starts; starting again in ${minutes(wait)}`
        : 'The activity had ended'
    ctx.log.push({ event: 'quick-end', quickEnds: s.quickEnds })
  } else {
    s.quickEnds = 0
    s.status = 'The activity had ended'
  }
  s.startNotBefore = Math.max(now, s.lastStartAt + wait)
  return s.startNotBefore
}

const minutes = (ms: number) => {
  const m = Math.round(ms / MINUTE)
  return m === 1 ? '1 minute' : `${m} minutes`
}

/** A pending (202) answer: an identical request is in flight. Retry it. */
function pending(s: ActivityState, now: number): number {
  s.failures += 1
  s.backoffUntil = now + failureBackoff(s.failures)
  return s.backoffUntil
}

async function start(
  s: ActivityState,
  card: Card,
  ctx: Ctx,
  opts: { test: boolean; replace: boolean },
): Promise<number | null> {
  const { now, client, viewerId } = ctx
  const replace = opts.replace || s.replaceNext
  const body = {
    ...card.content,
    key: activityKey(viewerId),
    replace,
    expiresInSeconds: EXPIRES_IN_SECONDS,
    staleAfterSeconds: STALE_AFTER_SECONDS,
  }
  s.window.push(now)
  s.lastStartAt = now
  const r = await client.start(
    body,
    idem('start', s, body.key, { ...body, now }),
  )
  if (!r.ok) return failed(s, r, 'start', ctx)
  if (r.pending) return pending(s, now)
  s.activity = {
    id: r.activityId ?? activityKey(viewerId),
    startedAt: now,
    expiresAt: r.expiresAt
      ? Date.parse(r.expiresAt)
      : now + EXPIRES_IN_SECONDS * 1000,
    test: opts.test,
    accepted: r.accepted !== 0,
    proven: false,
  }
  // No device took it: counted, so the restart that follows backs off.
  if (r.accepted === 0) s.noDevice += 1
  else {
    s.noDevice = 0
    s.startNotBefore = 0
  }
  s.ops += 1
  s.failures = 0
  s.deliberate = false
  s.replaceNext = false
  s.undelivered = 0
  s.undeliveredSince = null
  s.sent = card.content
  s.sentMajor = card.major
  s.sentMinor = card.minor
  s.lastSentAt = now
  s.lastError = null
  s.status =
    r.accepted === 0
      ? 'Started, but no iPhone took it (is Hark installed and signed in?)'
      : opts.test
        ? 'Test activity sent'
        : `Showing ${card.content.title}`
  ctx.log.push({
    event: 'started',
    activityId: s.activity.id,
    replace,
    accepted: r.accepted,
    title: card.content.title,
  })
  return null
}

async function end(
  s: ActivityState,
  body: EndRequest,
  ctx: Ctx,
  why: string,
): Promise<number | null> {
  const { now, client } = ctx
  const id = s.activity!.id
  const holdUntil = s.activity!.startedAt + FIRST_UPDATE_DELAY_MS
  if (now < holdUntil) return holdUntil
  s.window.push(now)
  const r = await client.end(id, body, idem('end', s, id, body))
  if (!r.ok) return failed(s, r, 'end', ctx)
  if (r.pending) return pending(s, now)
  if (r.accepted === 0) {
    const wait = notDelivered(s, 'end', ctx)
    if (wait !== null) return wait
    // Never delivered: forget the card here. On the phone it shows its
    // last delivered state until Hark's expiry (at most eight hours).
    ctx.log.push({ event: 'end-undelivered', activityId: id, why })
    forgetEnded(s, now)
    s.status = `Ended, but the iPhone never got it: the card stays until it expires`
    s.lastError = {
      at: now,
      message: `end: not delivered after ${END_ATTEMPTS} tries (accepted 0); the card expires on its own`,
    }
    return null
  }
  delivered(s)
  ctx.log.push({ event: 'ended', activityId: id, why })
  if (s.focus) s.ended[s.focus.key] = now
  s.activity = null
  s.sent = null
  s.sentMajor = null
  s.sentMinor = null
  s.ops += 1
  s.failures = 0
  s.lastEndAt = now
  s.lastSentAt = now
  s.lastError = null
  s.status = `Ended: ${body.status}`
  return null
}

/**
 * An update or end reached a device: any undelivered run is over, and the
 * card is proven live (its later end is no quick end).
 */
function delivered(s: ActivityState): void {
  s.undelivered = 0
  s.undeliveredSince = null
  s.drops = 0
  s.quickEnds = 0
  if (s.activity) s.activity.proven = true
}

/** Forget an ended card (its focus isn't shown again). */
function forgetEnded(s: ActivityState, now: number): void {
  if (s.focus) s.ended[s.focus.key] = now
  s.activity = null
  s.sent = null
  s.sentMajor = null
  s.sentMinor = null
  s.ops += 1
  s.failures = 0
  s.undelivered = 0
  s.undeliveredSince = null
  s.lastEndAt = now
  s.lastSentAt = now
}

/**
 * Hark stored an update or end but no device took it (`accepted: 0`):
 * keep the content pending and retry, backing off. Updates undelivered
 * for DROPPED_AFTER_MS mean iOS dropped the start: start again (replacing
 * our own card, after the start gap), at most MAX_DROP_RESTARTS times
 * before waiting longer. Returns when to step again, or null when an end
 * has used its tries (the caller gives up on it).
 */
function notDelivered(
  s: ActivityState,
  op: 'update' | 'end',
  ctx: Ctx,
): number | null {
  const { now } = ctx
  s.undelivered += 1
  s.undeliveredSince ??= now
  ctx.log.push({ event: 'undelivered', op, attempts: s.undelivered })
  if (op === 'end' && s.undelivered >= END_ATTEMPTS) return null
  if (op === 'update' && now - s.undeliveredSince >= DROPPED_AFTER_MS) {
    s.drops += 1
    const since = Math.round((now - s.undeliveredSince) / 1000)
    ctx.log.push({
      event: 'dropped',
      activityId: s.activity?.id ?? null,
      drops: s.drops,
    })
    s.activity = null
    s.sent = null
    s.sentMajor = null
    s.sentMinor = null
    s.undelivered = 0
    s.undeliveredSince = null
    s.replaceNext = true
    s.lastError = {
      at: now,
      message: `update: not delivered for ${since}s (accepted 0); iOS likely dropped the start (MissingUpdateToken)`,
    }
    if (s.drops > MAX_DROP_RESTARTS) {
      s.backoffUntil = now + DROPPED_WAIT_MS
      s.status =
        'Updates keep not reaching the iPhone; trying again in 15 minutes'
      return s.backoffUntil
    }
    s.status = 'Updates weren’t reaching the iPhone; starting the card again'
    return Math.max(now, s.lastStartAt + MIN_START_GAP_MS)
  }
  s.backoffUntil = now + undeliveredBackoff(s.undelivered)
  s.status = 'Waiting for the iPhone to take updates'
  s.lastError = {
    at: now,
    message: `${op}: not delivered to any device (accepted 0); retrying`,
  }
  return s.backoffUntil
}

/** The card's end when we end without a Final (focus off, nothing on). */
function quietEnd(s: ActivityState, why: string): EndRequest {
  return {
    status: s.sent?.status ?? 'Sportsline',
    symbol: s.sent?.symbol ?? 'terminal',
    detail: why,
    dismissAfterSeconds: 0,
  }
}

/**
 * One step. `candidates` are what's on now with their cards (any order);
 * the state is copied, never changed in place.
 */
export async function step(
  prev: ActivityState,
  settings: ActivitySettings,
  candidates: ReadonlyArray<Candidate>,
  ctx: Omit<Ctx, 'log'>,
): Promise<StepResult> {
  const s: ActivityState = structuredClone(prev)
  const log: Array<LogEvent> = []
  const c: Ctx = { ...ctx, log }
  const { now } = ctx
  const done = (wakeAt: number | null): StepResult => ({
    state: s,
    wakeAt,
    log,
  })

  for (const [k, at] of Object.entries(s.ended))
    if (now - at > ENDED_FORGET_MS) delete s.ended[k]
  const room = windowRoom(s.window, now)
  s.window = room.recent
  if (now < s.backoffUntil) return done(s.backoffUntil)
  if (room.openAt > now) return done(room.openAt)

  const focus = chooseFocus(
    s.focus,
    candidates,
    settings,
    now,
    new Set(Object.keys(s.ended)),
  )
  if (focus && focus.key !== s.focus?.key) {
    log.push({
      event: 'focus',
      from: s.focus?.key ?? null,
      to: focus.key,
      rank: focus.rank,
    })
    s.focus = { key: focus.key, since: now, rank: focus.rank }
  } else if (focus && s.focus) s.focus.rank = focus.rank

  // ── Nothing to show ──────────────────────────────────────────────────
  if (!focus) {
    if (s.focus) log.push({ event: 'focus', from: s.focus.key, to: null })
    s.focus = null
    if (!s.activity) {
      s.idleSince = null
      // A settings change with nothing on doesn't license taking another
      // integration's slot hours later.
      s.deliberate = false
      if (!s.lastError || now >= s.backoffUntil)
        s.status = settings.mode === 'off' ? 'Off' : 'Nothing live to show'
      return done(null)
    }
    if (settings.mode === 'off')
      return done(
        await end(s, quietEnd(s, 'Live Activity turned off'), c, 'off'),
      )
    s.idleSince ??= now
    const until = s.activity.test
      ? s.activity.startedAt + TEST_SHOWS_MS
      : s.idleSince + IDLE_END_MS
    if (now < until) return done(until)
    return done(await end(s, quietEnd(s, 'Nothing live right now'), c, 'idle'))
  }
  s.idleSince = null
  const card = focus.card

  // ── Over: end with the Final ─────────────────────────────────────────
  if (card.end) {
    if (!s.activity) {
      // Never start a card only to end it.
      s.ended[focus.key] = now
      s.focus = null
      return done(now)
    }
    return done(await end(s, card.end, c, 'final'))
  }

  // ── No card on the phone: start one ──────────────────────────────────
  if (!s.activity) {
    const startAt = Math.max(
      s.lastStartAt + MIN_START_GAP_MS,
      s.deliberate ? 0 : s.lastEndAt + AFTER_END_HOLD_MS,
      // A no-device or quick-end backoff; the owner asking overrides it.
      s.deliberate ? 0 : s.startNotBefore,
    )
    if (now < startAt) return done(startAt)
    const wait = await start(s, card, c, { test: false, replace: s.deliberate })
    return done(wait)
  }

  // ── Eight hours are nearly up: start afresh under the same key ───────
  if (now >= s.activity.expiresAt - RENEW_BEFORE_EXPIRY_MS) {
    const startAt = s.lastStartAt + MIN_START_GAP_MS
    if (now < startAt) return done(startAt)
    log.push({ event: 'renew', activityId: s.activity.id })
    return done(await start(s, card, c, { test: false, replace: true }))
  }

  // ── Update what changed, paced ───────────────────────────────────────
  const changed = changedFields(s.sent, card.content)
  if (Object.keys(changed).length === 0) {
    s.sentMajor = card.major
    s.sentMinor = card.minor
    return done(null)
  }
  const kind = card.major !== s.sentMajor || s.activity.test ? 'major' : 'minor'
  // The first update waits for the iPhone to register its update token.
  const at = Math.max(
    sendAfter(s.lastSentAt, kind, card.league),
    s.activity.startedAt + FIRST_UPDATE_DELAY_MS,
  )
  if (now < at) return done(at)
  // Retrying an undelivered update: send the whole card, so the first
  // push that lands repaints everything.
  const body = s.undelivered > 0 ? { ...card.content } : changed
  const id = s.activity.id
  s.window.push(now)
  const r = await c.client.update(id, body, idem('update', s, id, body))
  if (!r.ok) return done(failed(s, r, 'update', c))
  if (r.pending) return done(pending(s, now))
  if (r.accepted === 0) return done(notDelivered(s, 'update', c))
  delivered(s)
  s.ops += 1
  s.failures = 0
  s.sent = card.content
  s.sentMajor = card.major
  s.sentMinor = card.minor
  s.lastSentAt = now
  s.lastError = null
  s.activity.test = false
  s.status = `Showing ${card.content.title}`
  log.push({ event: 'updated', kind, fields: Object.keys(body).join(',') })
  return done(null)
}

/**
 * The settings screen's test: start (taking the slot, since the owner
 * asked) a test card, a minute after any other start at the soonest.
 */
export async function sendTest(
  prev: ActivityState,
  style: HarkStyle,
  ctx: Omit<Ctx, 'log'>,
): Promise<StepResult & { sent: boolean; retryInSeconds: number | null }> {
  const s: ActivityState = structuredClone(prev)
  const log: Array<LogEvent> = []
  const { now } = ctx
  const startAt = Math.max(s.lastStartAt + MIN_START_GAP_MS, s.backoffUntil)
  if (now < startAt)
    return {
      state: s,
      wakeAt: null,
      log,
      sent: false,
      retryInSeconds: Math.ceil((startAt - now) / 1000),
    }
  const wait = await start(
    s,
    testCard(style),
    { ...ctx, log },
    { test: true, replace: true },
  )
  const sent = wait === null
  if (sent) {
    s.focus = null
    s.idleSince = null
  }
  return {
    state: s,
    wakeAt: sent ? now + TEST_SHOWS_MS : wait,
    log,
    sent,
    retryInSeconds: null,
  }
}
