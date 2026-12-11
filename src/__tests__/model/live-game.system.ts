/**
 * LiveGame on tear's Cloudflare host: the production Durable Object, its
 * alarm loop, D1 (every migration applied) and the LiveHub relay, with the
 * MLB Source as the fake `source` service the test answers.
 *
 * Actions: the schedule sync's `track`, a Game page's `refresh`, time
 * passing (so the alarm fires), and the Source's reply to an open poll: a
 * new play, a Revision, an Overturn, a Removal, the Game going final, or a
 * 429. A system runs one action per step, so the overlap comes from the
 * platform: a track or refresh lands while a poll's Source call is open
 * (which opens the object's input gate), and the gate's choice of what runs
 * next is tear's, recorded in the token.
 *
 * Invariants:
 * - `one-source-call`: at most one Source call open per Game (polls take
 *   turns; a refresh racing the alarm must not double-poll);
 * - `play-once`: once polls are answered, D1 holds each Source play exactly
 *   once, and exactly the plays the Source last reported;
 * - `ended-stays-ended`: a Game polled to its end has no alarm;
 * - `loop-alive`: a tracked Game that hasn't ended, with no poll in
 *   flight, has its next poll scheduled.
 */

import { readFileSync, readdirSync } from 'node:fs'
import { cloudflare } from '@anomaly/tear-cloudflare'
import { assert, choice, knownBug, reply, test } from '@anomaly/tear/mbt'
import { GAME_PK, feedOf } from './feed'
import type { Choice, ReplyPart, World } from '@anomaly/tear/mbt'
import type { FakeGame, FakePlay } from './feed'

const GAME_ID = 'gm_1'
const NODE = `do:LiveGame/${GAME_ID}`

const migrationsDir = new URL('../../../drizzle/', import.meta.url)
const MIGRATIONS = readdirSync(migrationsDir)
  .filter((f) => f.endsWith('.sql'))
  .sort()
  .map((f) => readFileSync(new URL(f, migrationsDir), 'utf8'))
  .join('\n--> statement-breakpoint\n')

interface GameSnap {
  ended: boolean
  alarm: number | null
  alarmRunning: boolean
  errors: number
  plays: Array<{ key: string; status: string }>
  overturns: Array<string>
}

/** A pending alarm's time in ms; a running one is the poll in flight. */
type AlarmRow = { alarmNs: bigint; running: boolean } | null
const alarmMs = (row: AlarmRow) =>
  row && !row.running ? Number(row.alarmNs / 1_000_000n) : null

const edge = cloudflare({
  wrangler: new URL('./wrangler.tear.toml', import.meta.url),
  env: ({ urls }) => ({ SOURCE_URL: urls.source ?? '', MIGRATIONS }),
  // Everything is read from the LiveGame's node: it's the node that moves
  // when a poll lands (an untouched node keeps its last snapshot). D1 is
  // read with the object's storage, read-only, never waking anything.
  observe: (node, cf) => {
    if (!node.startsWith('do:LiveGame/')) return {}
    const file = cf.storageFile(node)
    const rows = cf.d1<{ item_key: string; kind: string; status: string }>(
      'DB',
      'select item_key, kind, status from timeline_items where game_id = ? order by item_key',
      GAME_ID,
    )
    return {
      ended: file.exists && file.get('ended') === true,
      alarm: file.exists ? alarmMs(file.alarm()) : null,
      alarmRunning: file.exists && file.alarm()?.running === true,
      errors: file.exists
        ? ((file.get('errors') as number | undefined) ?? 0)
        : 0,
      plays: rows
        .filter((r) => r.kind === 'play')
        .map((r) => ({ key: r.item_key, status: r.status })),
      overturns: rows
        .filter((r) => r.kind === 'overturn')
        .map((r) => r.item_key),
    } satisfies GameSnap
  },
})

type SourceReply =
  | 'play-out'
  | 'play-homer'
  | 'revise'
  | 'overturn'
  | 'remove'
  | 'final'
  | 'rate-limited'

type Act =
  | { worker: { method: 'POST'; path: '/setup' | '/track' | '/refresh' } }
  | { source: { call: string; part: ReplyPart; kind: SourceReply } }
  | { env: { kind: 'advance'; by: { ms: number } } }

interface State {
  setUp: boolean
  tracked: boolean
  /** What the Source reports now. */
  game: FakeGame
  /** What it reported in its last 200, if any. */
  served: FakeGame | null
  /** A track was sent while a poll's Source call was open. */
  trackedDuringPoll: boolean
}

/** Filed: an ended Game can keep an alarm and poll the Source again. */
const STALE_ALARM_ISSUE =
  'https://github.com/blazewalker59/sportsline/issues/103'

/** The Source after a reply, or null when that reply doesn't apply now. */
function next(game: FakeGame, kind: SourceReply): FakeGame | null {
  const plays = game.plays
  const last = plays.at(-1)
  const before = plays.at(-2)?.awayScore ?? 0
  const add = (event: FakePlay['event']): FakeGame => ({
    ...game,
    plays: [
      ...plays,
      {
        index: (last?.index ?? -1) + 1,
        event,
        awayScore: (last?.awayScore ?? 0) + (event === 'Home Run' ? 1 : 0),
      },
    ],
  })
  switch (kind) {
    case 'play-out':
      return game.final || plays.length >= 4 ? null : add('Flyout')
    case 'play-homer':
      return game.final || plays.length >= 4 ? null : add('Home Run')
    case 'revise':
      // The scorer changes an out to a hit: the same play, new facts.
      return last?.event === 'Flyout'
        ? {
            ...game,
            plays: [...plays.slice(0, -1), { ...last, event: 'Single' }],
          }
        : null
    case 'overturn':
      // A home run is overturned on review: the run comes off the board.
      return last?.event === 'Home Run'
        ? {
            ...game,
            plays: [
              ...plays.slice(0, -1),
              { ...last, event: 'Flyout', awayScore: before },
            ],
          }
        : null
    case 'remove':
      return last ? { ...game, plays: plays.slice(0, -1) } : null
    case 'final':
      return game.final ? null : { ...game, final: true }
    case 'rate-limited':
      return game
  }
}

const REPLIES: Array<SourceReply> = [
  'play-out',
  'play-homer',
  'revise',
  'overturn',
  'remove',
  'final',
  'rate-limited',
]

const gameSnap = (w: Pick<World, 'snapshots'>) =>
  w.snapshots[NODE] as GameSnap | undefined
const sourceCalls = (w: Pick<World, 'calls'>) =>
  w.calls.filter((c) => c.service === 'source')

export default test<Act, State>({
  id: 'live-game',
  description:
    'LiveGame: track, refresh and the alarm loop against a fake MLB Source',
  maxSteps: 12,
  // A poll may still wait on the Source when the steps run out.
  allowPending: true,
  hosts: { worker: edge },
  links: {
    worker: ['do:LiveGame/*'],
    'do:LiveGame/*': ['source', 'do:LiveHub/*'],
  },
  services: ['source'],
  state: () => ({
    setUp: false,
    tracked: false,
    game: { plays: [], final: false },
    served: null,
    trackedDuringPoll: false,
  }),
  choices(w): Array<Choice<Act>> {
    if (!w.state.setUp)
      return [choice<Act>({ worker: { method: 'POST', path: '/setup' } })]
    const open = sourceCalls(w)
    const out: Array<Choice<Act>> = [
      choice<Act>(
        { worker: { method: 'POST', path: '/track' } },
        w.state.tracked ? 1 : 4,
      ),
      choice<Act>({ worker: { method: 'POST', path: '/refresh' } }),
      // Past a live poll's delay (10s), or a failed poll's retry (30–60s).
      choice<Act>(
        { env: { kind: 'advance', by: { ms: 11_000 } } },
        open.length > 0 ? 1 : 4,
      ),
      choice<Act>({ env: { kind: 'advance', by: { ms: 61_000 } } }),
    ]
    for (const call of open) {
      for (const kind of REPLIES) {
        const after = next(w.state.game, kind)
        if (!after) continue
        const part =
          kind === 'rate-limited'
            ? reply.json(429, { message: 'Too Many Requests' })
            : reply.json(200, feedOf(after))
        out.push(
          choice<Act>(
            { source: { call: call.id, part, kind } },
            kind.startsWith('play') ? 4 : kind === 'rate-limited' ? 1 : 3,
          ),
        )
      }
    }
    return out
  },
  act(w, a) {
    if ('worker' in a) {
      if (a.worker.path === '/setup') w.state.setUp = true
      if (a.worker.path === '/track') {
        w.state.tracked = true
        if (sourceCalls(w).length > 0) w.state.trackedDuringPoll = true
      }
      w.hosts.worker.send(a.worker)
    } else if ('source' in a) {
      const after = next(w.state.game, a.source.kind)
      if (after && a.source.kind !== 'rate-limited') {
        w.state.game = after
        w.state.served = after
      }
      w.services.source.reply(a.source.call, a.source.part)
    } else {
      w.env.advance(a.env.by.ms)
    }
  },
  reply(_w, sent, value) {
    const r = value as { status?: number } | undefined
    const path = (sent.action as { path?: string }).path
    if (r && typeof r.status === 'number')
      assert(
        r.status === 200 || (path === '/refresh' && r.status === 502),
        'worker-ok',
        `${JSON.stringify(sent.action)} answered ${r.status}`,
      )
  },
  check(w) {
    const calls = sourceCalls(w)
    assert(
      calls.length <= 1,
      'one-source-call',
      `${calls.length} Source calls open at once: ${calls.map((c) => c.path).join(', ')}`,
    )
    for (const c of calls)
      assert(
        c.path === `/api/v1.1/game/${GAME_PK}/feed/live`,
        'source-path',
        `polled ${c.path}`,
      )

    const g = gameSnap(w)
    if (g?.ended && (g.alarm !== null || g.alarmRunning)) {
      // Known: a track() while a poll waits on the Source queues a second
      // alarm run. Either run's retry alarm can outlive the Game's end,
      // and the queued run polls the ended Game.
      if (w.state.trackedDuringPoll)
        knownBug('ended-game-polled-again', { issue: STALE_ALARM_ISSUE })
      assert(
        false,
        'ended-stays-ended',
        g.alarmRunning
          ? 'the alarm is polling an ended Game'
          : `ended Game has an alarm at ${g.alarm}`,
      )
    }
    if (w.state.tracked && g && !g.ended && calls.length === 0 && g.errors < 20)
      assert(
        g.alarm !== null,
        'loop-alive',
        'a tracked, unfinished Game has no poll scheduled',
      )

    const served = w.state.served
    const d1 = g
    if (served && d1 && calls.length === 0 && served.plays.length > 0) {
      const keys = d1.plays.map((p) => p.key)
      assert(
        new Set(keys).size === keys.length,
        'play-once',
        `a play stored twice: ${keys.join(', ')}`,
      )
      const want = served.plays.map((p) => `pa:${p.index}`).sort()
      assert(
        JSON.stringify([...keys].sort()) === JSON.stringify(want),
        'play-once',
        `D1 has plays [${keys.join(', ')}], the Source reported [${want.join(', ')}]`,
      )
    }
  },
})

export { edge }
