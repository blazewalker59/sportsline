/**
 * The Live Activity state machine against a fake Hark: one request a step,
 * paced, coalesced, and every failure folded into state. Nothing here (or
 * anywhere in tests) reaches the real Hark.
 */

import { describe, expect, it } from 'vitest'
import type { ActivitySettings, ActivityState } from '@/lib/liveActivity/engine'
import type { Candidate } from '@/lib/liveActivity/focus'
import type { GameFacts } from '@/lib/liveActivity/format'
import type { HarkClient, HarkResult } from '@/lib/liveActivity/hark'
import { gameCard } from '@/lib/liveActivity/format'
import {
  AFTER_END_HOLD_MS,
  BASKETBALL_MAJOR_GAP_MS,
  DROPPED_AFTER_MS,
  END_ATTEMPTS,
  FIRST_UPDATE_DELAY_MS,
  IDLE_END_MS,
  MAJOR_GAP_MS,
  MAX_PER_MINUTE,
  MINOR_GAP_MS,
  MIN_START_GAP_MS,
  noDeviceBackoff,
  quickEndBackoff,
} from '@/lib/liveActivity/pacing'
import {
  BLOCKED_RETRY_MS,
  EXPIRES_IN_SECONDS,
  INITIAL_STATE,
  TEST_SHOWS_MS,
  activityKey,
  changedFields,
  sendTest,
  step,
} from '@/lib/liveActivity/engine'

const T0 = Date.parse('2026-12-06T20:00:00Z')
const AUTO: ActivitySettings = {
  mode: 'auto',
  pinnedGameId: null,
  pinnedLeagueRowId: null,
  style: 'hero',
}

interface Call {
  op: 'start' | 'update' | 'end'
  id?: string
  body: Record<string, unknown>
  key: string
}

const OK: HarkResult = {
  ok: true,
  status: 200,
  activityId: 'act_1',
  sequence: 0,
  accepted: 1,
  expiresAt: null,
  pending: false,
}

/** A Hark that answers from a queue (OK once it runs out) and records calls. */
function fakeHark(answers: Array<HarkResult> = []) {
  const calls: Array<Call> = []
  const next = () => Promise.resolve(answers.shift() ?? OK)
  const client: HarkClient = {
    start: (body, key) => {
      calls.push({ op: 'start', body: { ...body }, key })
      return next()
    },
    update: (id, body, key) => {
      calls.push({ op: 'update', id, body: { ...body }, key })
      return next()
    },
    end: (id, body, key) => {
      calls.push({ op: 'end', id, body: { ...body }, key })
      return next()
    },
  }
  return { client, calls }
}

const fail = (
  status: number,
  extra: Partial<Extract<HarkResult, { ok: false }>> = {},
): HarkResult => ({
  ok: false,
  status,
  code: null,
  error: `HTTP ${status}`,
  activityId: null,
  retryAfterMs: null,
  ...extra,
})

function facts(overrides: Partial<GameFacts> = {}): GameFacts {
  return {
    id: 'g1',
    league: 'nfl',
    status: 'live',
    score: { away: 7, home: 3 },
    segmentLabel: 'Q2 8:00',
    away: {
      abbreviation: 'KC',
      colors: { primary: '#e31837', secondary: '#ffb81c' },
    },
    home: {
      abbreviation: 'DEN',
      colors: { primary: '#fb4f14', secondary: '#002244' },
    },
    ...overrides,
  }
}

const game = (
  overrides: Partial<GameFacts> = {},
  rank = 60,
  now = T0,
): Candidate => ({
  key: `game:${overrides.id ?? 'g1'}`,
  rank,
  card: gameCard(facts(overrides), null, null, 'hero', now),
})

/** Run steps, carrying state; returns the last result. */
async function run(
  hark: ReturnType<typeof fakeHark>,
  state: ActivityState,
  now: number,
  candidates: Array<Candidate>,
  settings = AUTO,
) {
  return step(state, settings, candidates, {
    viewerId: 'u1',
    client: hark.client,
    now,
  })
}

/**
 * A state with an activity up a while (past its first-update hold),
 * showing `card`, last sent at `now`.
 */
async function showing(candidate: Candidate, now = T0) {
  const hark = fakeHark()
  const r = await run(hark, INITIAL_STATE, now, [candidate])
  expect(hark.calls.map((c) => c.op)).toEqual(['start'])
  r.state.activity!.startedAt -= FIRST_UPDATE_DELAY_MS
  return r.state
}

describe('starting', () => {
  it('starts once with the stable key, not displacing another card', async () => {
    const hark = fakeHark()
    const r = await run(hark, INITIAL_STATE, T0, [game()])
    expect(hark.calls).toHaveLength(1)
    expect(hark.calls[0].body).toMatchObject({
      title: 'KC @ DEN',
      status: 'KC 7 – 3 DEN · Q2 8:00',
      key: activityKey('u1'),
      replace: false,
      expiresInSeconds: EXPIRES_IN_SECONDS,
      style: 'hero',
    })
    expect(r.state.activity?.id).toBe('act_1')
    expect(r.state.focus?.key).toBe('game:g1')
    expect(r.log.map((e) => e.event)).toEqual(['focus', 'started'])
  })

  it('takes the slot (replace) when the owner asked, and only then', async () => {
    const hark = fakeHark()
    await run(hark, { ...INITIAL_STATE, deliberate: true }, T0, [game()])
    expect(hark.calls[0].body.replace).toBe(true)
  })

  it('forgets the owner’s say-so once nothing is on', async () => {
    const hark = fakeHark()
    const idle = await run(hark, { ...INITIAL_STATE, deliberate: true }, T0, [])
    expect(idle.state.deliberate).toBe(false)
    await run(hark, idle.state, T0 + 3_600_000, [game({}, 60, T0 + 3_600_000)])
    expect(hark.calls[0].body.replace).toBe(false)
  })

  it('never starts twice within a minute', async () => {
    const hark = fakeHark([fail(500)])
    const first = await run(hark, INITIAL_STATE, T0, [game()])
    expect(first.state.activity).toBeNull()
    const second = await run(
      hark,
      { ...first.state, backoffUntil: 0 },
      T0 + 20_000,
      [game()],
    )
    expect(hark.calls).toHaveLength(1)
    expect(second.wakeAt).toBe(T0 + MIN_START_GAP_MS)
  })

  it('doesn’t start a card only to end it', async () => {
    const hark = fakeHark()
    const r = await run(hark, INITIAL_STATE, T0, [game({ status: 'final' })])
    // A Final isn't a candidate unless it's the focus; as one, it's skipped.
    expect(hark.calls).toEqual([])
    expect(r.state.activity).toBeNull()
  })

  it('reports a start no iPhone took', async () => {
    const hark = fakeHark([{ ...OK, accepted: 0 }])
    const r = await run(hark, INITIAL_STATE, T0, [game()])
    expect(r.state.status).toMatch(/no iPhone/)
  })
})

describe('updating', () => {
  it('sends only what changed', () => {
    const a = game().card.content
    const b = game({ score: { away: 14, home: 3 } }).card.content
    expect(changedFields(a, b)).toEqual({ status: 'KC 14 – 3 DEN · Q2 8:00' })
    expect(changedFields(a, a)).toEqual({})
    expect(changedFields(null, a)).toEqual(a)
  })

  it('sends a score soon, but not inside the major gap', async () => {
    const state = await showing(game())
    const hark = fakeHark()
    const scored = game({ score: { away: 14, home: 3 } })
    const early = await run(hark, state, T0 + 2_000, [scored])
    expect(hark.calls).toEqual([])
    expect(early.wakeAt).toBe(T0 + MAJOR_GAP_MS)
    const later = await run(hark, early.state, T0 + MAJOR_GAP_MS, [scored])
    expect(hark.calls).toHaveLength(1)
    expect(hark.calls[0]).toMatchObject({
      op: 'update',
      id: 'act_1',
      body: { status: 'KC 14 – 3 DEN · Q2 8:00' },
    })
    expect(later.state.sent?.status).toBe('KC 14 – 3 DEN · Q2 8:00')
  })

  it('waits longer between baskets', async () => {
    const state = await showing(
      game({ league: 'nba', segmentLabel: 'Q2 8:00' }),
    )
    const hark = fakeHark()
    const r = await run(hark, state, T0 + 15_000, [
      game({
        league: 'nba',
        segmentLabel: 'Q2 7:40',
        score: { away: 9, home: 3 },
      }),
    ])
    expect(hark.calls).toEqual([])
    expect(r.wakeAt).toBe(T0 + BASKETBALL_MAJOR_GAP_MS)
  })

  it('refreshes the clock alone only every few minutes', async () => {
    const state = await showing(game())
    const hark = fakeHark()
    const clock = game({ segmentLabel: 'Q2 6:30' })
    const r = await run(hark, state, T0 + 60_000, [clock])
    expect(hark.calls).toEqual([])
    expect(r.wakeAt).toBe(T0 + MINOR_GAP_MS)
    await run(hark, r.state, T0 + MINOR_GAP_MS, [clock])
    expect(hark.calls.map((c) => c.body)).toEqual([
      { status: 'KC 7 – 3 DEN · Q2 6:30', progress: 0.39 },
    ])
  })

  it('coalesces a burst into one update carrying the latest card', async () => {
    let state = await showing(game())
    const hark = fakeHark()
    for (const [t, away] of [
      [1_000, 10],
      [3_000, 14],
      [6_000, 17],
    ] as const)
      state = (
        await run(hark, state, T0 + t, [game({ score: { away, home: 3 } })])
      ).state
    expect(hark.calls).toEqual([])
    await run(hark, state, T0 + MAJOR_GAP_MS, [
      game({ score: { away: 17, home: 3 } }),
    ])
    expect(hark.calls).toHaveLength(1)
    expect(hark.calls[0].body.status).toBe('KC 17 – 3 DEN · Q2 8:00')
  })

  it('keeps within its own per-minute cap', async () => {
    const state = await showing(game())
    const hark = fakeHark()
    const full = {
      ...state,
      window: Array.from({ length: MAX_PER_MINUTE }, (_, i) => T0 + i),
    }
    const r = await run(hark, full, T0 + 30_000, [
      game({ score: { away: 14, home: 3 } }),
    ])
    expect(hark.calls).toEqual([])
    expect(r.wakeAt).toBe(T0 + 60_000)
  })

  it('gives each write its own Idempotency-Key, and a retry the same one', async () => {
    const state = await showing(game())
    const scored = game({ score: { away: 14, home: 3 } })
    const hark = fakeHark([fail(503)])
    const failed = await run(hark, state, T0 + MAJOR_GAP_MS, [scored])
    const retried = await run(hark, failed.state, failed.state.backoffUntil, [
      scored,
    ])
    expect(hark.calls[0].key).toBe(hark.calls[1].key)
    await run(hark, retried.state, retried.state.lastSentAt + MAJOR_GAP_MS, [
      game({ score: { away: 21, home: 3 } }),
    ])
    expect(hark.calls[2].key).not.toBe(hark.calls[1].key)
  })
})

describe('switching focus', () => {
  it('repaints the same card silently rather than starting another', async () => {
    const state = await showing(game({ id: 'a' }, 35))
    const hark = fakeHark()
    const later = T0 + 10 * 60_000
    const r = await run(hark, state, later, [
      game({ id: 'a' }, 35, later),
      game(
        { id: 'b', away: { abbreviation: 'BUF', colors: null } },
        100,
        later,
      ),
    ])
    expect(r.state.focus?.key).toBe('game:b')
    expect(hark.calls.map((c) => c.op)).toEqual(['update'])
    expect(hark.calls[0].body.title).toBe('BUF @ DEN')
  })
})

describe('ending', () => {
  it('ends a Final with its status and symbol, then holds the slot', async () => {
    const state = await showing(game())
    const hark = fakeHark()
    const final = game({
      status: 'final',
      score: { away: 27, home: 24 },
      segmentLabel: null,
    })
    const r = await run(hark, state, T0 + 60_000, [final])
    expect(hark.calls[0]).toMatchObject({
      op: 'end',
      id: 'act_1',
      body: {
        status: 'Final: KC 27 – 24 DEN',
        symbol: 'success',
        dismissAfterSeconds: 900,
      },
    })
    expect(r.state.activity).toBeNull()
    expect(r.state.ended['game:g1']).toBe(T0 + 60_000)
    // The next thing waits for the Final to be seen.
    const next = game({ id: 'g2' }, 35, T0 + 120_000)
    const held = await run(hark, r.state, T0 + 120_000, [final, next])
    expect(hark.calls).toHaveLength(1)
    expect(held.wakeAt).toBe(T0 + 60_000 + AFTER_END_HOLD_MS)
    await run(hark, held.state, T0 + 60_000 + AFTER_END_HOLD_MS, [final, next])
    expect(hark.calls.map((c) => c.op)).toEqual(['end', 'start'])
  })

  it('ends after a while with nothing to show', async () => {
    const state = await showing(game())
    const hark = fakeHark()
    const idle = await run(hark, state, T0 + 60_000, [])
    expect(hark.calls).toEqual([])
    expect(idle.wakeAt).toBe(T0 + 60_000 + IDLE_END_MS)
    const r = await run(hark, idle.state, T0 + 60_000 + IDLE_END_MS, [])
    expect(hark.calls[0]).toMatchObject({
      op: 'end',
      body: { status: 'KC 7 – 3 DEN · Q2 8:00', symbol: 'build' },
    })
    expect(r.state.activity).toBeNull()
  })

  it('ends at once when turned off, and then sends nothing', async () => {
    const state = await showing(game())
    const hark = fakeHark()
    const off = { ...AUTO, mode: 'off' as const }
    const r = await run(hark, state, T0 + 1_000, [game()], off)
    expect(hark.calls.map((c) => c.op)).toEqual(['end'])
    const after = await run(hark, r.state, T0 + 120_000, [game()], off)
    expect(hark.calls).toHaveLength(1)
    expect(after.state.status).toBe('Off')
  })
})

describe('Hark’s answers', () => {
  it('adopts our own card when a start conflicts with it', async () => {
    const hark = fakeHark([
      fail(409, { code: 'ACTIVE_ACTIVITY_CONFLICT', activityId: 'act_old' }),
    ])
    const r = await run(hark, INITIAL_STATE, T0, [game()])
    expect(r.state.activity?.id).toBe('act_old')
    expect(r.state.sent).toBeNull()
    expect(r.wakeAt).toBe(T0)
    // Next step repaints it fully, by update (no second start).
    await run(hark, r.state, T0 + 1, [game()])
    expect(hark.calls.map((c) => c.op)).toEqual(['start', 'update'])
    expect(hark.calls[1]).toMatchObject({
      id: 'act_old',
      body: { title: 'KC @ DEN' },
    })
  })

  it('waits for another integration’s card rather than displacing it', async () => {
    const hark = fakeHark([fail(409, { code: 'ACTIVE_ACTIVITY_CONFLICT' })])
    const r = await run(hark, INITIAL_STATE, T0, [game()])
    expect(r.state.activity).toBeNull()
    expect(r.wakeAt).toBe(T0 + BLOCKED_RETRY_MS)
    expect(r.state.status).toMatch(/Another Live Activity/)
  })

  it('starts afresh (after the gap) when an update finds the card terminal', async () => {
    const state = await showing(game())
    const hark = fakeHark([
      fail(409, { error: 'Live Activity is already terminal' }),
    ])
    const r = await run(hark, state, T0 + MAJOR_GAP_MS, [
      game({ score: { away: 14, home: 3 } }),
    ])
    expect(r.state.activity).toBeNull()
    expect(r.wakeAt).toBe(T0 + MIN_START_GAP_MS)
    await run(hark, r.state, T0 + MIN_START_GAP_MS, [
      game({ score: { away: 14, home: 3 } }),
    ])
    expect(hark.calls.map((c) => c.op)).toEqual(['update', 'start'])
  })

  it('treats an unknown activity like an ended one', async () => {
    const state = await showing(game())
    const hark = fakeHark([fail(404, { error: 'Live Activity not found' })])
    const r = await run(hark, state, T0 + MAJOR_GAP_MS, [
      game({ score: { away: 14, home: 3 } }),
    ])
    expect(r.state.activity).toBeNull()
  })

  it('backs off as long as a 429 asks', async () => {
    const hark = fakeHark([fail(429, { retryAfterMs: 60_000 })])
    const r = await run(hark, INITIAL_STATE, T0, [game()])
    expect(r.state.backoffUntil).toBe(T0 + 60_000)
    const blocked = await run(hark, r.state, T0 + 30_000, [game()])
    expect(hark.calls).toHaveLength(1)
    expect(blocked.wakeAt).toBe(T0 + 60_000)
  })

  it('backs off doubling on 5xx and network failures, then recovers', async () => {
    const state = await showing(game())
    const scored = game({ score: { away: 14, home: 3 } })
    const hark = fakeHark([fail(502), fail(0, { code: 'NETWORK' })])
    const a = await run(hark, state, T0 + MAJOR_GAP_MS, [scored])
    expect(a.state.failures).toBe(1)
    expect(a.state.backoffUntil - (T0 + MAJOR_GAP_MS)).toBe(15_000)
    const b = await run(hark, a.state, a.state.backoffUntil, [scored])
    expect(b.state.failures).toBe(2)
    expect(b.state.backoffUntil - a.state.backoffUntil).toBe(30_000)
    const c = await run(hark, b.state, b.state.backoffUntil, [scored])
    expect(c.state.failures).toBe(0)
    expect(c.state.lastError).toBeNull()
  })

  it('stops for a long while on an unknown webhook', async () => {
    const hark = fakeHark([fail(404, { error: 'Unknown webhook' })])
    const r = await run(hark, INITIAL_STATE, T0, [game()])
    expect(r.state.backoffUntil).toBe(T0 + 30 * 60_000)
    expect(r.state.status).toMatch(/webhook/)
  })

  it('retries a 202 (an identical request still in flight)', async () => {
    const state = await showing(game())
    const hark = fakeHark([{ ...OK, pending: true }])
    const r = await run(hark, state, T0 + MAJOR_GAP_MS, [
      game({ score: { away: 14, home: 3 } }),
    ])
    expect(r.state.sent?.status).toBe('KC 7 – 3 DEN · Q2 8:00')
    expect(r.wakeAt).toBeGreaterThan(T0 + MAJOR_GAP_MS)
  })
})

describe('expiry', () => {
  it('renews under the same key before eight hours are up', async () => {
    const state = await showing(game())
    const hark = fakeHark([{ ...OK, activityId: 'act_2' }])
    const late = state.activity!.expiresAt - 5 * 60_000
    const r = await run(hark, state, late, [game({}, 60, late)])
    expect(hark.calls[0]).toMatchObject({
      op: 'start',
      body: { replace: true, key: activityKey('u1') },
    })
    expect(r.state.activity?.id).toBe('act_2')
  })
})

describe('the test card', () => {
  it('takes the slot, then gives way to something real by update', async () => {
    const hark = fakeHark()
    const t = await sendTest(INITIAL_STATE, 'hero', {
      viewerId: 'u1',
      client: hark.client,
      now: T0,
    })
    expect(t.sent).toBe(true)
    expect(hark.calls[0].body).toMatchObject({
      title: 'Sportsline',
      replace: true,
    })
    const real = game({}, 60, T0 + 1_000)
    const paced = await run(hark, t.state, T0 + 1_000, [real])
    expect(paced.wakeAt).toBe(T0 + FIRST_UPDATE_DELAY_MS)
    await run(hark, paced.state, T0 + FIRST_UPDATE_DELAY_MS, [real])
    expect(hark.calls.map((c) => c.op)).toEqual(['start', 'update'])
    expect(hark.calls[1].body).toMatchObject({ title: 'KC @ DEN' })
  })

  it('ends after a while with nothing real', async () => {
    const hark = fakeHark()
    const t = await sendTest(INITIAL_STATE, 'hero', {
      viewerId: 'u1',
      client: hark.client,
      now: T0,
    })
    const early = await run(hark, t.state, T0 + 1_000, [])
    expect(early.wakeAt).toBe(T0 + TEST_SHOWS_MS)
    await run(hark, early.state, T0 + TEST_SHOWS_MS, [])
    expect(hark.calls.map((c) => c.op)).toEqual(['start', 'end'])
  })

  it('refuses within a minute of another start', async () => {
    const hark = fakeHark()
    const state = await showing(game())
    const t = await sendTest(state, 'hero', {
      viewerId: 'u1',
      client: hark.client,
      now: T0 + 10_000,
    })
    expect(t.sent).toBe(false)
    expect(t.retryInSeconds).toBe(50)
    expect(hark.calls).toEqual([])
  })
})

describe('updates no iPhone took (accepted: 0)', () => {
  const undelivered: HarkResult = { ...OK, accepted: 0 }
  const scored = game({ score: { away: 14, home: 3 } })

  it('holds the first update until the iPhone can take it, coalescing meanwhile', async () => {
    const hark = fakeHark()
    const started = await run(hark, INITIAL_STATE, T0, [game()])
    let state = started.state
    for (const t of [2_000, 12_000])
      state = (
        await run(hark, state, T0 + t, [
          game({ score: { away: 7 + t / 1000, home: 3 } }),
        ])
      ).state
    const held = await run(hark, state, T0 + 15_000, [scored])
    expect(held.wakeAt).toBe(T0 + FIRST_UPDATE_DELAY_MS)
    await run(hark, held.state, T0 + FIRST_UPDATE_DELAY_MS, [scored])
    expect(hark.calls.map((c) => c.op)).toEqual(['start', 'update'])
    expect(hark.calls[1].body).toEqual({ status: 'KC 14 – 3 DEN · Q2 8:00' })
  })

  it('holds an early end too', async () => {
    const hark = fakeHark()
    const started = await run(hark, INITIAL_STATE, T0, [game()])
    const final = game({ status: 'final', score: { away: 7, home: 3 } })
    const r = await run(hark, started.state, T0 + 5_000, [final])
    expect(hark.calls.map((c) => c.op)).toEqual(['start'])
    expect(r.wakeAt).toBe(T0 + FIRST_UPDATE_DELAY_MS)
  })

  it('keeps the update pending and retries it, backing off, with a new key', async () => {
    const state = await showing(game())
    const hark = fakeHark([undelivered, undelivered])
    const at = T0 + MAJOR_GAP_MS
    const a = await run(hark, state, at, [scored])
    expect(a.state.sent?.status).toBe('KC 7 – 3 DEN · Q2 8:00')
    expect(a.state.undelivered).toBe(1)
    expect(a.wakeAt).toBe(at + 10_000)
    expect(a.state.status).toMatch(/Waiting for the iPhone/)
    expect(a.state.lastError?.message).toMatch(/accepted 0/)
    const b = await run(hark, a.state, at + 10_000, [scored])
    expect(b.wakeAt).toBe(at + 10_000 + 20_000)
    const c = await run(hark, b.state, at + 30_000, [scored])
    // Landed: pending content is now sent, the run is over.
    expect(c.state.sent?.status).toBe('KC 14 – 3 DEN · Q2 8:00')
    expect(c.state.undelivered).toBe(0)
    expect(c.state.lastError).toBeNull()
    const keys = hark.calls.map((x) => x.key)
    expect(new Set(keys).size).toBe(3)
    // A retry sends the whole card.
    expect(hark.calls[1].body).toMatchObject({
      title: 'KC @ DEN',
      status: 'KC 14 – 3 DEN · Q2 8:00',
    })
  })

  it('restarts with replace after a few minutes of undelivered updates', async () => {
    let state = await showing(game())
    const hark = fakeHark(Array.from({ length: 10 }, () => undelivered))
    let now = T0 + MAJOR_GAP_MS
    let r = await run(hark, state, now, [scored])
    while (r.state.activity && hark.calls.length < 10) {
      now = r.wakeAt!
      r = await run(hark, r.state, now, [scored])
    }
    state = r.state
    expect(state.activity).toBeNull()
    expect(state.drops).toBe(1)
    expect(state.replaceNext).toBe(true)
    expect(state.lastError?.message).toMatch(/MissingUpdateToken/)
    expect(now - (T0 + MAJOR_GAP_MS)).toBeGreaterThanOrEqual(DROPPED_AFTER_MS)
    expect(hark.calls.every((c) => c.op === 'update')).toBe(true)
    // Then a fresh start taking our own slot, a minute after the last.
    const h2 = fakeHark()
    await run(
      h2,
      state,
      Math.max(r.wakeAt!, state.lastStartAt + MIN_START_GAP_MS),
      [scored],
    )
    expect(h2.calls[0]).toMatchObject({
      op: 'start',
      body: { replace: true, key: activityKey('u1') },
    })
  })

  it('waits longer once restarting hasn’t helped', async () => {
    const state = await showing(game())
    const hark = fakeHark([undelivered])
    const now = T0 + MAJOR_GAP_MS
    const r = await run(
      hark,
      {
        ...state,
        drops: 2,
        undelivered: 4,
        undeliveredSince: now - DROPPED_AFTER_MS,
      },
      now,
      [scored],
    )
    expect(r.state.drops).toBe(3)
    expect(r.wakeAt).toBe(now + 15 * 60_000)
    expect(r.state.status).toMatch(/15 minutes/)
  })

  it('retries an undelivered end, then gives up and notes the card will expire', async () => {
    const state = await showing(game())
    const hark = fakeHark(
      Array.from({ length: END_ATTEMPTS }, () => undelivered),
    )
    const final = game({
      status: 'final',
      score: { away: 27, home: 24 },
      segmentLabel: null,
    })
    let now = T0 + 60_000
    let r = await run(hark, state, now, [final])
    for (let i = 1; i < END_ATTEMPTS; i++) {
      expect(r.state.activity).not.toBeNull()
      now = r.wakeAt!
      r = await run(hark, r.state, now, [final])
    }
    expect(hark.calls.map((c) => c.op)).toEqual(Array(END_ATTEMPTS).fill('end'))
    expect(new Set(hark.calls.map((c) => c.key)).size).toBe(END_ATTEMPTS)
    expect(r.state.activity).toBeNull()
    expect(r.state.ended['game:g1']).toBe(now)
    expect(r.state.lastError?.message).toMatch(/expires on its own/)
  })

  it('an end that lands after a miss clears the run', async () => {
    const state = await showing(game())
    const hark = fakeHark([undelivered])
    const final = game({
      status: 'final',
      score: { away: 27, home: 24 },
      segmentLabel: null,
    })
    const a = await run(hark, state, T0 + 60_000, [final])
    const b = await run(hark, a.state, a.wakeAt!, [final])
    expect(b.state.activity).toBeNull()
    expect(b.state.lastError).toBeNull()
    expect(b.state.status).toMatch(/^Ended/)
  })
})

describe('cards that end before they’re seen (409 terminal)', () => {
  const terminal = fail(409, { error: 'Live Activity is already terminal' })
  const noDevice: HarkResult = { ...OK, accepted: 0 }
  const score = (n: number, now: number) =>
    game({ score: { away: n, home: 3 } }, 60, now)

  /**
   * Start, then the first update (after the hold) finds the card terminal.
   * Returns the state after the terminal, and when the next start may go.
   */
  async function cycle(
    state: ActivityState,
    now: number,
    startAnswer: HarkResult,
    n: number,
  ) {
    const hark = fakeHark([startAnswer, terminal])
    const started = await run(hark, state, now, [score(n, now)])
    expect(hark.calls.map((c) => c.op)).toEqual(['start'])
    const at = now + FIRST_UPDATE_DELAY_MS
    const ended = await run(hark, started.state, at, [score(n + 1, at)])
    expect(hark.calls.map((c) => c.op)).toEqual(['start', 'update'])
    return { state: ended.state, at, nextStart: ended.wakeAt! }
  }

  it('backs off between starts no iPhone takes, and never waits long', async () => {
    let state = INITIAL_STATE
    let now = T0
    const gaps: Array<number> = []
    for (let i = 1; i <= 5; i++) {
      const c = await cycle(state, now, noDevice, i * 10)
      expect(c.state.noDevice).toBe(i)
      expect(c.state.activity).toBeNull()
      // Nothing starts before the backoff, even on a fresh signal.
      const early = fakeHark()
      await run(early, c.state, c.nextStart - 1, [score(99, c.nextStart - 1)])
      expect(early.calls).toEqual([])
      gaps.push(c.nextStart - now)
      state = c.state
      now = c.nextStart
    }
    expect(gaps).toEqual([1, 2, 4, 5, 5].map((m) => m * 60_000))
    expect(noDeviceBackoff(50)).toBe(5 * 60_000)
    expect(state.status).toMatch(/No iPhone took/)

    // A device takes the next start: the run is over at once.
    const hark = fakeHark()
    const back = await run(hark, state, now, [score(70, now)])
    expect(hark.calls.map((c) => c.op)).toEqual(['start'])
    expect(back.state.noDevice).toBe(0)
    expect(back.state.startNotBefore).toBe(0)
  })

  it('spaces out cards that keep ending right after a start the phone took', async () => {
    // Each of these starts alerted the phone: at most a few, not one a minute.
    let state = INITIAL_STATE
    let now = T0
    const gaps: Array<number> = []
    for (let i = 1; i <= 4; i++) {
      const c = await cycle(state, now, OK, i * 10)
      expect(c.state.quickEnds).toBe(i)
      gaps.push(c.nextStart - now)
      state = c.state
      now = c.nextStart
    }
    expect(gaps).toEqual([1, 5, 10, 20].map((m) => m * 60_000))
    expect(quickEndBackoff(9)).toBe(30 * 60_000)
    expect(state.status).toMatch(/keeps ending/)
  })

  it('restarts after the gap, as before, once a card had lived', async () => {
    const state = await showing(game())
    const scored = game({ score: { away: 14, home: 3 } })
    const hark = fakeHark([OK, terminal])
    const live = await run(
      hark,
      { ...state, quickEnds: 2 },
      T0 + MAJOR_GAP_MS,
      [scored],
    )
    // An update reached the phone: the card is proven, the run forgotten.
    expect(live.state.activity?.proven).toBe(true)
    expect(live.state.quickEnds).toBe(0)
    const later = T0 + 10 * 60_000
    const ended = await run(hark, live.state, later, [
      game({ score: { away: 21, home: 3 } }, 60, later),
    ])
    expect(ended.state.activity).toBeNull()
    expect(ended.state.quickEnds).toBe(0)
    expect(ended.wakeAt).toBe(later)
  })

  it('leaves failures as they were: a terminal card is no success', async () => {
    const state = await showing(game())
    const hark = fakeHark([terminal])
    const r = await run(hark, { ...state, failures: 2 }, T0 + MAJOR_GAP_MS, [
      game({ score: { away: 14, home: 3 } }),
    ])
    expect(r.state.failures).toBe(2)
  })

  it('repaints, rather than restarts, on a sequence conflict', async () => {
    const state = await showing(game())
    const hark = fakeHark([fail(409, { error: 'Sequence conflict' })])
    const scored = game({ score: { away: 14, home: 3 } })
    const r = await run(hark, state, T0 + MAJOR_GAP_MS, [scored])
    expect(r.state.activity?.id).toBe('act_1')
    expect(r.state.sent).toBeNull()
    const again = await run(hark, r.state, r.wakeAt!, [scored])
    expect(hark.calls.map((c) => c.op)).toEqual(['update', 'update'])
    // The whole card, onto the same activity.
    expect(hark.calls[1]).toMatchObject({
      id: 'act_1',
      body: { title: 'KC @ DEN', status: 'KC 14 – 3 DEN · Q2 8:00' },
    })
    expect(again.state.failures).toBe(0)
  })

  it('moves to a fresh key, rather than restarts, on an idempotency conflict', async () => {
    const state = await showing(game())
    const hark = fakeHark([
      fail(409, { error: 'Idempotency key reused with a new payload' }),
    ])
    const scored = game({ score: { away: 14, home: 3 } })
    const r = await run(hark, state, T0 + MAJOR_GAP_MS, [scored])
    expect(r.state.activity?.id).toBe('act_1')
    await run(hark, r.state, r.wakeAt!, [scored])
    expect(hark.calls.map((c) => c.op)).toEqual(['update', 'update'])
    expect(hark.calls[1].key).not.toBe(hark.calls[0].key)
  })

  it('lets the owner’s own start through a backoff', async () => {
    const c = await cycle(INITIAL_STATE, T0, noDevice, 10)
    const backedOff = { ...c.state, startNotBefore: T0 + 10 * 60_000 }
    const now = T0 + 2 * MIN_START_GAP_MS
    // On its own the engine waits…
    const idle = fakeHark()
    await run(idle, backedOff, now, [score(20, now)])
    expect(idle.calls).toEqual([])
    // …but a settings change (deliberate) starts at once.
    const hark = fakeHark()
    await run(hark, { ...backedOff, deliberate: true }, now, [score(20, now)])
    expect(hark.calls.map((call) => call.op)).toEqual(['start'])
    // So does the settings screen's test.
    const t = await sendTest(backedOff, 'hero', {
      viewerId: 'u1',
      client: fakeHark().client,
      now,
    })
    expect(t.sent).toBe(true)
  })
})
