/**
 * A Viewer's LiveCard end to end on the real migrations. Apple is a
 * stand-in that answers as told; nothing reaches the network. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { memoryCtx } from '../../helpers/durable'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type * as Stakes from '@/lib/liveCard/stakes'
import type { CloudflareEnv, Database } from '@/lib/db'
import type {
  CardMoment,
  LiveCard as LiveCardClass,
} from '@/lib/liveCard/LiveCard'
import type { CardGame, CardStakeIn } from '@/lib/liveCard/facts'
import { cardStateSchema } from '@/lib/liveCard/schema'
import { forgetSwitch } from '@/lib/liveCard/switch'

const state = vi.hoisted(() => ({
  stakes: null as null | Array<unknown>,
  db: null as unknown,
  reports: [] as Array<string>,
}))
vi.mock('cloudflare:workers', () => ({
  DurableObject: class {
    constructor(
      public ctx: unknown,
      public env: unknown,
    ) {}
  },
}))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: (_e: unknown, _s: string, error: Error) => {
    state.reports.push(error.message)
    return Promise.resolve()
  },
}))
vi.mock('@/lib/liveCard/stakes', async (original) => {
  const mod = await original<typeof Stakes>()
  return {
    readStakes: (...args: Parameters<typeof mod.readStakes>) =>
      state.stakes ? Promise.resolve(state.stakes) : mod.readStakes(...args),
  }
})
vi.mock('@/lib/push/apnsToken', () => ({
  providerTokens: () => () => Promise.resolve('jwt'),
}))

const START = Date.parse('2026-12-27T18:00:00.000Z')
const SEC = 1_000
const MIN = 60 * SEC
const HOUR = 60 * MIN
const DEVICE = 'ab'.repeat(32)
const START_TOKEN = 'cd'.repeat(40)
const UPDATE = 'ef'.repeat(40)
const ENDPOINT = `apns:production:${DEVICE}`

interface Sent {
  at: number
  token: string
  type: string
  priority: string
  aps: {
    event?: string
    timestamp: number
    attributes?: { cardId: string }
    'content-state': unknown
    'stale-date'?: number
    'dismissal-date'?: number
    'input-push-token'?: number
    alert?: { title: string; body: string; sound?: string }
  }
}
type Answer = number | [number, string] | 'timeout'

describe.skipIf(!isBun)('LiveCard', () => {
  let card: LiveCardClass
  let ctx: ReturnType<typeof memoryCtx>
  let env: CloudflareEnv
  let sqlite: Awaited<ReturnType<typeof sqliteDb>>['sqlite']
  let sent: Array<Sent>
  let answer: (s: Sent) => Answer
  let logs: Array<string>
  let rev: number

  const events = () => sent.map((s) => s.aps.event ?? 'ordinary')
  const last = () => sent.at(-1)!
  const only = (event: string) => sent.filter((s) => s.aps.event === event)
  const ordinary = () => sent.filter((s) => s.type === 'alert')

  /** Move the clock on, running each alarm when it falls due. */
  const pass = async (ms: number) => {
    const until = Date.now() + ms
    for (let i = 0; i < 5_000; i++) {
      const at = await ctx.storage.getAlarm()
      if (at === null || at > until) break
      vi.setSystemTime(Math.max(at, Date.now()))
      await ctx.storage.deleteAlarm()
      await card.alarm()
    }
    vi.setSystemTime(until)
  }
  const game = (
    id = 'gm_1',
    over: Partial<CardGame> & { score?: [number, number] } = {},
    stake: CardStakeIn | null = {
      prediction: false,
      starters: 0,
      followed: true,
    },
  ) => {
    const { score = [0, 0], ...rest } = over
    return card.game('u1', {
      rev: ++rev,
      stake,
      game: {
        id,
        league: 'nfl',
        status: 'live',
        startsAt: '2026-12-27T18:00:00.000Z',
        sportsDay: '2026-12-27',
        label: 'Q1 9:00',
        away: {
          id: 'tm_a',
          abbr: 'BUF',
          logo: 'nfl/buf',
          color: '#00338D',
          score: score[0],
        },
        home: {
          id: 'tm_h',
          abbr: 'KC',
          logo: 'nfl/kc',
          color: '#E31837',
          score: score[1],
        },
        text: 'Kickoff',
        ...rest,
      },
    })
  }
  const cardId = () => only('start').at(-1)!.aps.attributes!.cardId
  const confirm = (id = cardId(), token = UPDATE) =>
    card.confirm('u1', 'dev1', id, token)
  const moment = (id = 'it_1', over: Partial<CardMoment> = {}) =>
    card.moment('u1', {
      id,
      gameIds: ['gm_1'],
      endpoint: ENDPOINT,
      message: {
        title: 'FOLLOWING · Touchdown',
        body: 'Allen 12 yard run',
        url: '/',
        tag: 'gm_1',
      },
      ...over,
    })
  /** What its storage has, opened when rows are sealed. */
  const onDisk = async () =>
    (
      await (await import('@/lib/sealed/keys')).sealer(state.db as never, 'u1')
    ).openValue('u1', 'live_card', ctx.data.get('state'))
  /** A card up and proven. */
  const up = async () => {
    await game()
    await pass(5 * SEC)
    expect(await confirm()).toBe(true)
    await pass(15 * SEC)
  }
  const reborn = async () => {
    const { LiveCard } = await import('@/lib/liveCard/LiveCard')
    card = new LiveCard(ctx as unknown as DurableObjectState, env)
  }
  const switchOn = (viewer = '*') =>
    sqlite.run(
      `INSERT INTO live_activity_switch VALUES ('${viewer}','2026-12-27')`,
    )

  beforeEach(async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(START)
    const opened = await sqliteDb()
    sqlite = opened.sqlite
    state.db = opened.db as unknown as Database
    state.reports = []
    state.stakes = null
    sent = []
    logs = []
    rev = 0
    answer = () => 200
    for (const level of ['log', 'warn', 'error'] as const)
      vi.spyOn(console, level).mockImplementation((...args) => {
        logs.push(args.map(String).join(' '))
      })
    vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
      const headers = init.headers as Record<string, string>
      const s: Sent = {
        at: Date.now(),
        token: url.split('/').at(-1)!,
        type: headers['apns-push-type'],
        priority: headers['apns-priority'],
        aps: (JSON.parse(init.body as string) as { aps: Sent['aps'] }).aps,
      }
      sent.push(s)
      expect((init.body as string).length).toBeLessThan(3_072)
      if (s.type === 'liveactivity')
        cardStateSchema.parse(s.aps['content-state'])
      const a = answer(s)
      if (a === 'timeout')
        return Promise.reject(new DOMException('slow', 'TimeoutError'))
      const [status, reason] = typeof a === 'number' ? [a, ''] : a
      return Promise.resolve(
        new Response(status === 200 ? null : JSON.stringify({ reason }), {
          status,
        }),
      )
    })
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','u1@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO teams (id,league,name,abbreviation) VALUES ('tm_a','nfl','Bills','BUF'),('tm_h','nfl','Chiefs','KC')",
    )
    for (const id of ['gm_1', 'gm_2', 'gm_3', 'gm_4'])
      sqlite.run(
        `INSERT INTO games (id,league,sports_day,starts_at,status,away_team_id,home_team_id,away_score,home_score,updated_at) VALUES ('${id}','nfl','2026-12-27','2026-12-27T18:00:00Z','live','tm_a','tm_h',0,0,'x')`,
      )
    sqlite.run(
      "INSERT INTO api_tokens (id,viewer_id,name,prefix,token_hash,scopes,created_at,kind) VALUES ('dev1','u1','Phone','sl','h','[]','2026-12-27','device')",
    )
    sqlite.run(
      `INSERT INTO push_subscriptions (endpoint,viewer_id,p256dh,auth,created_at,token_id) VALUES ('${ENDPOINT}','u1','','','x','dev1')`,
    )
    sqlite.run(
      `INSERT INTO live_activity_phones VALUES ('dev1','u1','production','${START_TOKEN}',1,18,'x')`,
    )
    switchOn()
    forgetSwitch()
    env = {
      DB: {},
      IOS_APP_IDS: 'V9VDN6JF7R.dev.sportsline.phone',
      APNS_KEY_ID: 'KEY1234567',
      APNS_PRIVATE_KEY: 'p8',
    } as unknown as CloudflareEnv
    ctx = memoryCtx()
    await reborn()
  })
  afterEach(() => {
    // Whatever happened: no token, nor part of one, in any log or report.
    for (const token of [DEVICE, START_TOKEN, UPDATE])
      expect([...logs, ...state.reports].join('\n')).not.toContain(
        token.slice(0, 12),
      )
    vi.useRealTimers()
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  describe('starting', () => {
    it('sends one start, shaped as agreed', async () => {
      await game()
      await pass(10 * SEC)
      expect(events()).toEqual(['start'])
      expect(last()).toMatchObject({
        token: START_TOKEN,
        type: 'liveactivity',
        priority: '10',
        aps: {
          'attributes-type': 'SportslineCard',
          'input-push-token': 1,
          alert: { title: 'BUF @ KC', body: 'Live' },
        },
      })
      expect(last().aps.alert).not.toHaveProperty('sound')
      expect(Object.keys(last().aps.attributes!)).toEqual(['cardId'])
      expect(last().aps['stale-date']).toBe(Math.floor(last().at / 1000) + 360)
    })

    it('leaves Alerts alone until the phone proves it’s up', async () => {
      await game()
      await pass(10 * SEC)
      expect(await moment()).toBe('sent')
      expect(events()).toEqual(['start', 'ordinary'])
      await confirm()
      await pass(15 * SEC)
      await moment('it_2')
      expect(last()).toMatchObject({
        token: UPDATE,
        priority: '10',
        aps: { event: 'update', alert: { sound: 'default' } },
      })
      expect(ordinary()).toHaveLength(1)
    })

    it('isn’t retried when nobody answers, and a late answer still counts', async () => {
      await game()
      for (let i = 0; i < 60; i++) {
        await game('gm_1', { text: `Play ${i}` })
        await pass(MIN)
      }
      expect(events()).toEqual(['start'])
      expect(await confirm()).toBe(true)
      await pass(15 * SEC)
      await moment()
      expect(ordinary()).toHaveLength(0)
    })

    it('tries again only for a new Game, half an hour on, twice at most', async () => {
      await game()
      await pass(5 * MIN)
      await game('gm_2')
      await pass(20 * MIN)
      expect(events()).toEqual(['start'])
      await game('gm_2', { text: 'more' })
      await pass(10 * MIN)
      expect(events()).toEqual(['start', 'start'])
      await pass(5 * MIN)
      await game('gm_3')
      await pass(3 * HOUR)
      expect(only('start')).toHaveLength(2)
      // Hearing from the app lifts that.
      await card.phonesChanged('u1', 'dev1')
      await game('gm_4')
      await pass(5 * SEC)
      expect(only('start')).toHaveLength(3)
    })

    it('tries once more after a clear refusal, and no more', async () => {
      answer = () => [500, 'InternalServerError']
      await game()
      await pass(3 * HOUR)
      expect(events()).toEqual(['start', 'start'])
      expect(sent[1].at - sent[0].at).toBeGreaterThanOrEqual(2 * MIN)
      expect(state.reports).toHaveLength(1)
    })

    it('doesn’t try again when Apple didn’t answer: it may be up', async () => {
      answer = () => 'timeout'
      await game()
      await pass(3 * HOUR)
      expect(events()).toEqual(['start'])
      answer = () => 200
      await moment()
      expect(last().type).toBe('alert')
    })

    it('forgets a dead start token', async () => {
      answer = () => [410, 'Unregistered']
      await game()
      await pass(HOUR)
      expect(events()).toEqual(['start'])
      expect(sqlite.query('SELECT * FROM live_activity_phones').all()).toEqual(
        [],
      )
    })

    it('never starts for a Game already over', async () => {
      await game('gm_1', { status: 'final' })
      await pass(HOUR)
      expect(sent).toEqual([])
    })

    it('doesn’t start twice if it dies while Apple answers', async () => {
      await game()
      answer = () => {
        void reborn()
        return 200
      }
      await pass(5 * SEC)
      answer = () => 200
      // What was on disk when it died: the start counted, no card.
      const kept = structuredClone(await onDisk()) as {
        phones: Record<string, { card: unknown; starts: Array<number> }>
      }
      kept.phones.dev1.card = null
      ctx.data.set('state', kept)
      await reborn()
      await game('gm_1', { text: 'more' })
      await pass(20 * MIN)
      expect(events()).toEqual(['start'])
    })
  })

  describe('a moment', () => {
    it('lights the card once, however often it’s asked', async () => {
      await up()
      expect(await moment()).toBe('sent')
      const n = sent.length
      expect(await moment()).toBe('sent')
      await reborn()
      expect(await moment()).toBe('sent')
      expect(sent).toHaveLength(n)
      expect(ordinary()).toHaveLength(0)
    })

    it('has the score it’s about', async () => {
      await up()
      await game('gm_1', { score: [7, 0], text: 'Allen 12 yard run' })
      await moment()
      expect(last().aps['content-state']).toMatchObject({
        games: [{ away: { score: 7 } }],
        line: { text: 'Touchdown', moment: true, scored: 'away' },
      })
      await pass(5 * SEC)
      expect(last().aps.alert).toBeDefined()
    })

    it.each<[string, Answer]>([
      ['a dead card', [410, 'Unregistered']],
      ['a refusal', [429, 'TooManyRequests']],
      ['no answer', 'timeout'],
    ])('is an ordinary Alert after %s', async (_name, a) => {
      await up()
      answer = (s) => (s.token === UPDATE ? a : 200)
      expect(await moment()).toBe('sent')
      expect(events().slice(-2)).toEqual(['update', 'ordinary'])
      expect(await moment()).toBe('sent')
      expect(ordinary()).toHaveLength(1)
    })

    it('about a Game that isn’t on it is an ordinary Alert', async () => {
      await up()
      await moment('it_9', { gameIds: ['gm_9'] })
      expect(last().type).toBe('alert')
      await moment('it_10', { gameIds: [] })
      expect(last().type).toBe('alert')
    })

    it('neither way is tried again', async () => {
      await up()
      answer = () => [500, 'InternalServerError']
      expect(await moment()).toBe('failed')
      answer = () => 200
      expect(await moment()).toBe('sent')
    })

    it('past the hour’s limit is an ordinary Alert', async () => {
      sqlite.run('UPDATE live_activity_phones SET frequent_updates = 0')
      await up()
      for (let i = 0; i < 20; i++) await moment(`it_${i}`)
      expect(
        sent.filter((s) => s.type === 'liveactivity' && s.priority === '10')
          .length,
      ).toBe(15)
      expect(ordinary().length).toBe(20 - 14)
    })
  })

  describe('updating', () => {
    it('sends scores soon at 10, clocks once a minute at 5', async () => {
      await up()
      await pass(2 * MIN)
      const n = sent.length
      await game('gm_1', { score: [7, 0] })
      await pass(3 * SEC)
      expect(sent).toHaveLength(n + 1)
      expect(last().priority).toBe('10')
      expect(last().aps.alert).toBeUndefined()
      for (let i = 0; i < 12; i++) {
        await game('gm_1', { score: [7, 0], label: `Q1 8:${10 + i}` })
        await pass(5 * SEC)
      }
      expect(sent).toHaveLength(n + 2)
      expect(last().priority).toBe('5')
    })

    it('sends basketball at 5', async () => {
      await game('gm_1', { league: 'nba' })
      await pass(5 * SEC)
      await confirm()
      for (let i = 1; i < 20; i++) {
        await game('gm_1', { league: 'nba', score: [i * 2, 0] })
        await pass(7 * SEC)
      }
      expect(only('update').every((s) => s.priority === '5')).toBe(true)
      expect(only('update').length).toBeLessThanOrEqual(7)
    })

    it('refreshes while the Game is heard from, then goes out of date', async () => {
      await up()
      for (let i = 0; i < 4; i++) {
        await game()
        await pass(150 * SEC)
      }
      const n = only('update').length
      expect(n).toBeGreaterThanOrEqual(3)
      await pass(5 * MIN)
      const quiet = sent.length
      await pass(HOUR)
      expect(sent).toHaveLength(quiet)
    })

    it('never sends an earlier or equal timestamp', async () => {
      await up()
      for (let i = 0; i < 6; i++) await moment(`it_${i}`)
      vi.setSystemTime(Date.now() - 30 * SEC)
      await moment('it_back')
      const stamps = sent
        .filter((s) => s.type === 'liveactivity')
        .map((s) => s.aps.timestamp)
      expect(stamps).toEqual([...new Set(stamps)].sort((a, b) => a - b))
    })

    it('ignores older facts that arrive late', async () => {
      await up()
      await game('gm_1', { score: [14, 0] })
      rev = 1
      await game('gm_1', { score: [7, 0] })
      await pass(15 * SEC)
      expect(last().aps['content-state']).toMatchObject({
        games: [{ away: { score: 14 } }],
      })
    })

    it('waits longer each time Apple refuses', async () => {
      await up()
      answer = () => [429, 'TooManyRequests']
      const n = sent.length
      await game('gm_1', { score: [7, 0] })
      await pass(10 * MIN)
      expect(sent.length - n).toBeLessThan(8)
      expect(state.reports).toHaveLength(1)
    })
  })

  describe('Legs', () => {
    const legs = (
      now: number,
      legState: string,
      chance: number | null = 58,
    ) => {
      state.stakes = [
        {
          kind: 'prediction',
          name: 'Combo',
          versus: null,
          mine: null,
          theirs: null,
          value: null,
          url: '/',
          legs: [
            {
              name: 'Adler',
              stat: 'pts',
              now,
              target: 20,
              chance,
              state: legState,
            },
          ],
          moreLegs: 0,
        },
      ]
    }
    const nba = (text: string) => game('gm_1', { league: 'nba', text })
    beforeEach(async () => {
      legs(2, 'open')
      await nba('Tip-off')
      await pass(5 * SEC)
      await confirm()
      await pass(2 * MIN)
      sent = []
    })

    it('go out soon when one changes state, once a minute when a count does', async () => {
      legs(12, 'open')
      await nba('a')
      await pass(2 * SEC)
      const n = sent.length
      for (let i = 0; i < 10; i++) {
        legs(13 + (i % 3), 'open', 60 + i)
        await nba(`b${i}`)
        await pass(5 * SEC)
      }
      expect(sent.length - n).toBeLessThanOrEqual(1)
      expect(sent.every((s) => s.priority === '5')).toBe(true)
      await pass(10 * SEC)
      const m = sent.length
      legs(20, 'hit', null)
      await nba('c')
      await pass(12 * SEC)
      expect(sent).toHaveLength(m + 1)
      expect(last().priority).toBe('10')
      expect(last().aps.alert).toBeUndefined()
      // Taken back by a correction: that goes out too.
      legs(19, 'open')
      await nba('d')
      await pass(12 * SEC)
      expect(sent).toHaveLength(m + 2)
      expect(last().aps['content-state']).toMatchObject({
        stakes: [{ legs: [{ now: 19, state: 'open' }] }],
      })
    })

    it('and its moment make one alert and no second push', async () => {
      legs(20, 'hit', null)
      await nba('e')
      await moment('leg:pr_1:0')
      expect(sent).toHaveLength(1)
      expect(last().aps.alert).toBeDefined()
      expect(last().aps['content-state']).toMatchObject({
        stakes: [{ legs: [{ state: 'hit' }] }],
      })
      await pass(30 * SEC)
      expect(sent).toHaveLength(1)
      expect(ordinary()).toHaveLength(0)
    })

    it('still turn on a Final, as Kalshi settles them', async () => {
      legs(18, 'missed', null)
      await game('gm_1', { league: 'nba', status: 'final' })
      await pass(15 * SEC)
      const n = sent.length
      await pass(2 * MIN)
      expect(sent).toHaveLength(n)
      // Nothing more is heard from the Game.
      legs(18, 'hit', null)
      await pass(75 * SEC)
      expect(sent).toHaveLength(n + 1)
      expect(last().aps.alert).toBeUndefined()
      expect(last().aps['content-state']).toMatchObject({
        stakes: [{ legs: [{ state: 'hit' }] }],
      })
      await pass(10 * MIN)
      expect(only('end')).toHaveLength(1)
      expect(await ctx.storage.getAlarm()).toBeNull()
    })

    it('are new to a card from before them', async () => {
      const saved = (await onDisk()) as {
        phones: Record<string, { card: { sent: { legs?: string } } }>
      }
      delete saved.phones.dev1.card.sent.legs
      ctx.data.set('state', saved)
      await reborn()
      await nba('f')
      await pass(12 * SEC)
      expect(sent).toHaveLength(1)
      await nba('f')
      await pass(30 * SEC)
      expect(sent).toHaveLength(1)
    })
  })

  describe('ending', () => {
    it('keeps a Final ten minutes, then ends', async () => {
      await up()
      await game('gm_1', { status: 'final', score: [27, 24] })
      await pass(15 * SEC)
      expect(last().aps['content-state']).toMatchObject({
        games: [{ state: 'final', period: null }],
      })
      expect(last().aps['stale-date']! - Math.floor(last().at / 1000)).toBe(
        1800,
      )
      await pass(9 * MIN)
      expect(only('end')).toEqual([])
      await pass(2 * MIN)
      expect(only('end')).toHaveLength(1)
      expect(last().aps['dismissal-date']! - Math.floor(last().at / 1000)).toBe(
        1200,
      )
      expect(await ctx.storage.getAlarm()).toBeNull()
      // A Final's Alert after that arrives as one.
      await moment('late')
      expect(last().type).toBe('alert')
    })

    it('goes at once when the Game isn’t theirs any more', async () => {
      await up()
      await game('gm_1', {}, null)
      await pass(15 * SEC)
      expect(last().aps).toMatchObject({ event: 'end', 'dismissal-date': 1 })
    })

    it('hears of a Final from D1 when the LiveGame can’t say', async () => {
      await up()
      sqlite.run(
        "UPDATE games SET status='final', away_score=27, home_score=24 WHERE id='gm_1'",
      )
      await pass(30 * MIN)
      expect(only('end')).toHaveLength(1)
      expect(last().aps['content-state']).toMatchObject({
        games: [{ state: 'final', away: { score: 27 } }],
      })
    })

    it('after a swipe, isn’t back for the same Game but is for another', async () => {
      await up()
      await card.removed('u1', 'dev1', cardId(), 'dismissed')
      await moment()
      expect(last().type).toBe('alert')
      await game('gm_1', { score: [7, 0] })
      await pass(HOUR)
      expect(only('start')).toHaveLength(1)
      await game('gm_2')
      await pass(5 * SEC)
      expect(only('start')).toHaveLength(2)
      expect(last().aps['content-state']).toMatchObject({
        games: [{ id: 'gm_2' }],
      })
    })

    describe('gone with an app update', () => {
      const build = (id: string, b: string | null) =>
        card.confirm('u1', 'dev1', id, UPDATE, b)
      const says = (b: string | null, id = cardId()) =>
        card.removed('u1', 'dev1', id, 'dismissed', b)
      /** An hour of the Game, so nothing waits on the half hour. */
      const later = async () => {
        for (let i = 0; i < 12; i++) {
          await game('gm_1', { text: `Play ${Date.now()}` })
          await pass(5 * MIN)
        }
      }
      const begun = async (b: string | null) => {
        await game()
        await pass(5 * SEC)
        await build(cardId(), b)
        await pass(15 * SEC)
      }

      it('is lost, not swiped: the Game has one more, in its time', async () => {
        await begun('100')
        await pass(MIN)
        await says('200')
        await game('gm_1', { text: 'more' })
        await pass(10 * MIN)
        // Half an hour between starts, as ever; Alerts until then.
        expect(only('start')).toHaveLength(1)
        await moment()
        expect(ordinary()).toHaveLength(1)
        await later()
        expect(only('start')).toHaveLength(2)
        // And only one more, however it goes.
        await build(cardId(), '200')
        await pass(MIN)
        await says('300')
        await later()
        expect(only('start')).toHaveLength(2)
      })

      it('is a swipe when the build is the same, or unknown', async () => {
        for (const [had, now] of [
          ['100', '100'],
          [null, '200'],
          ['100', null],
        ]) {
          await ctx.storage.delete('state')
          await reborn()
          sent = []
          await begun(had)
          await says(now)
          await later()
          expect(only('start')).toHaveLength(1)
        }
      })

      it('is a swipe once the new build has had the card', async () => {
        await begun('100')
        // Still up after the update: the new build sends its token again.
        await build(cardId(), '200')
        await says('200')
        await later()
        expect(only('start')).toHaveLength(1)
      })
    })

    it('starts afresh once cards are switched off and on in the app', async () => {
      await up()
      await card.removed('u1', 'dev1', cardId(), 'dismissed')
      await game('gm_1', { text: 'a' })
      await pass(HOUR)
      expect(only('start')).toHaveLength(1)
      sqlite.run('DELETE FROM live_activity_phones')
      await card.phonesChanged('u1')
      sqlite.run(
        `INSERT INTO live_activity_phones VALUES ('dev1','u1','production','${START_TOKEN}',1,18,'x')`,
      )
      await card.phonesChanged('u1', 'dev1')
      await game('gm_1', { text: 'b' })
      await pass(5 * SEC)
      expect(only('start')).toHaveLength(2)
      expect(await confirm()).toBe(true)
    })

    it('says no to the token of a card it doesn’t want', async () => {
      await up()
      expect(await confirm('someone-else')).toBe(false)
      const old = cardId()
      await card.removed('u1', 'dev1', old, 'dismissed')
      expect(await confirm(old)).toBe(false)
    })
  })

  describe('renewing', () => {
    const NEXT = '12'.repeat(40)
    const aged = async (ms: number) => {
      await up()
      while (Date.now() < START + ms) {
        await game()
        await pass(2 * MIN)
      }
    }

    it('uses the next moment, and swaps when the new card answers', async () => {
      await aged(7 * HOUR + 16 * MIN)
      const old = cardId()
      await moment()
      expect(last()).toMatchObject({
        token: START_TOKEN,
        aps: {
          event: 'start',
          alert: { title: 'FOLLOWING · Touchdown', sound: 'default' },
        },
      })
      const next = cardId()
      expect(next).not.toBe(old)
      expect((await card.current('u1', 'dev1')).cardId).toBe(old)
      await confirm(next, NEXT)
      expect(last()).toMatchObject({
        token: UPDATE,
        aps: { event: 'end', 'dismissal-date': 1 },
      })
      expect((await card.current('u1', 'dev1')).cardId).toBe(next)
      await pass(2 * MIN)
      expect(ordinary()).toHaveLength(0)
      await moment('it_2')
      expect(last().token).toBe(NEXT)
    })

    it('gives an unproven moment to the old card within a minute or so', async () => {
      await aged(7 * HOUR + 16 * MIN)
      await moment()
      const n = sent.length
      await pass(65 * SEC)
      expect(sent.slice(n).filter((s) => s.aps.alert)).toEqual([
        expect.objectContaining({ token: UPDATE }),
      ])
      expect(ordinary()).toHaveLength(0)
    })

    it('or to an ordinary Alert when the old card is gone too', async () => {
      await aged(7 * HOUR + 16 * MIN)
      await moment()
      answer = (s) => (s.token === UPDATE ? [410, 'Unregistered'] : 200)
      await pass(65 * SEC)
      expect(ordinary()).toHaveLength(1)
    })

    it('happens by 7 h 45 without one, once', async () => {
      await aged(7 * HOUR + 50 * MIN)
      expect(only('start')).toHaveLength(2)
      expect(last().aps.alert).toBeUndefined()
      await pass(HOUR)
      expect(only('start')).toHaveLength(2)
      await moment()
      expect(last().type).toBe('alert')
    })
  })

  describe('the switch', () => {
    it('off: nothing starts, and Alerts are ordinary', async () => {
      sqlite.run('DELETE FROM live_activity_switch')
      await game()
      await pass(HOUR)
      await moment()
      expect(events()).toEqual(['ordinary'])
    })

    it('turned off ends the card and gives Alerts back; on brings one back', async () => {
      await up()
      sqlite.run('DELETE FROM live_activity_switch')
      await pass(31 * SEC)
      await moment()
      expect(last().type).toBe('alert')
      await pass(10 * MIN)
      expect(only('end')).toHaveLength(1)
      switchOn('u1')
      await pass(30 * MIN)
      await game()
      await pass(5 * SEC)
      expect(only('start')).toHaveLength(2)
    })

    it('unreadable is off', async () => {
      sqlite.run('DROP TABLE live_activity_switch')
      await game()
      await pass(MIN)
      expect(sent).toEqual([])
    })
  })

  describe('asked for by the app', () => {
    const show = async (gameId?: string) => {
      const got = await card.show('u1', 'dev1', gameId)
      if ('wait' in got) throw new Error('asked too often')
      return got
    }

    it('is one card for two taps at once, or a try again', async () => {
      await up()
      await card.removed('u1', 'dev1', cardId(), 'dismissed')
      const before = sent.length
      const [a, b] = await Promise.all([show('gm_1'), show()])
      expect(a.cardId).not.toBeNull()
      expect(b).toEqual(a)
      // Its token has come, but an answer was lost: still that card.
      expect(await confirm(a.cardId!)).toBe(true)
      await reborn()
      await pass(20 * SEC)
      expect((await show()).cardId).toBe(a.cardId)
      expect(sent.length).toBe(before)
    })

    it('is past a swipe and the limits, and isn’t counted in them', async () => {
      await up()
      const swipe = async (id: string) => {
        await card.removed('u1', 'dev1', id, 'dismissed')
        await pass(31 * SEC)
      }
      await swipe(cardId())
      for (let i = 0; i < 5; i++) {
        const { cardId: id } = await show('gm_1')
        expect(await confirm(id!)).toBe(true)
        await swipe(id!)
      }
      // Swiped again is a swipe again; another Game still gets its start.
      await game('gm_1', { score: [3, 0] })
      await pass(35 * MIN)
      expect(only('start')).toHaveLength(1)
      await game('gm_2')
      await pass(MIN)
      expect(only('start')).toHaveLength(2)
    })

    it('replaces a start still on its way, whose token is then refused', async () => {
      await game()
      await pass(5 * SEC)
      const started = cardId()
      const { cardId: id } = await show('gm_1')
      expect(id).not.toBe(started)
      expect(await confirm(started)).toBe(false)
      expect(await confirm(id!)).toBe(true)
      await game('gm_1', { score: [7, 0] })
      await pass(15 * SEC)
      expect(events()).toEqual(['start', 'update'])
    })

    it('takes down the old card at Apple, and orders what follows', async () => {
      await up()
      const old = 'a1'.repeat(40)
      await confirm(cardId(), old)
      const got = await show()
      expect(last()).toMatchObject({
        token: old,
        aps: { event: 'end', 'dismissal-date': 1 },
      })
      await confirm(got.cardId!)
      await game('gm_1', { score: [7, 0] })
      await pass(15 * SEC)
      expect(last().aps.event).toBe('update')
      expect(last().token).toBe(UPDATE)
      expect(last().aps.timestamp).toBeGreaterThan(got.timestamp!)
    })

    it('leaves moments to Alerts until its token comes, each sent once', async () => {
      await up()
      const got = await show('gm_1')
      expect(await moment('it_1')).toBe('sent')
      expect(ordinary()).toHaveLength(1)
      await confirm(got.cardId!)
      await pass(MIN)
      expect(await moment('it_1')).toBe('sent')
      expect(await moment('it_2')).toBe('sent')
      expect(ordinary()).toHaveLength(1)
      expect(only('update').filter((s) => s.aps.alert)).toHaveLength(1)
    })

    it('sends the moment an unproven renewal carried', async () => {
      await up()
      await pass(7.3 * HOUR)
      await game('gm_1', { score: [7, 0] })
      expect(await moment()).toBe('sent')
      expect(last().aps.event).toBe('start')
      await show()
      expect(ordinary()).toHaveLength(1)
      await pass(5 * MIN)
      expect(ordinary()).toHaveLength(1)
    })

    it('is given up on by itself, and counts against nothing', async () => {
      await up()
      await card.removed('u1', 'dev1', cardId(), 'dismissed')
      const before = sent.length
      await show()
      await pass(4 * MIN)
      expect(logs.join()).toContain('"asked":true')
      expect(state.reports).toEqual([])
      expect(await moment()).toBe('sent')
      expect(ordinary()).toHaveLength(1)
      await pass(9 * HOUR)
      expect((await card.current('u1', 'dev1')).cardId).toBeNull()
      expect(sent.length).toBe(before + 1)
    })

    it('has every live Game, the chosen one large for a while', async () => {
      const mine = { prediction: true, starters: 0, followed: false }
      await game('gm_1', {}, mine)
      await game('gm_2')
      await game('gm_3', { status: 'final' })
      const first = (g: Awaited<ReturnType<typeof show>>) =>
        g.state!.games.map((x) => x.id)
      const got = await show('gm_2')
      expect(got.canShow).toEqual(['gm_1', 'gm_2'])
      expect(first(got)).toEqual(['gm_2', 'gm_1'])
      await pass(31 * SEC)
      // One that isn't theirs is their own card all the same.
      expect(first(await show('gm_9')).sort()).toEqual(['gm_1', 'gm_2'])
    })
  })

  it('ends the card when the phone signs out or its Alerts go', async () => {
    await up()
    sqlite.run('DELETE FROM push_subscriptions')
    await card.phonesChanged('u1')
    expect(last().aps).toMatchObject({ event: 'end', 'dismissal-date': 1 })
    expect(await card.current('u1', 'dev1')).toEqual({
      cardId: null,
      timestamp: null,
      state: null,
      canShow: [],
    })
  })

  it('takes the card down and keeps nothing once the account is deleted', async () => {
    await up()
    // The account's rows go first.
    sqlite.run('DELETE FROM push_subscriptions')
    sqlite.run('DELETE FROM live_activity_phones')
    await card.forget()
    expect(last().aps).toMatchObject({ event: 'end', 'dismissal-date': 1 })
    expect(ctx.data.size).toBe(0)
    const before = sent.length
    // A Game heard of, or an Alert handed over, a moment too late.
    await game()
    await pass(HOUR)
    expect(sent).toHaveLength(before)
    expect(ctx.data.size).toBe(0)
  })
})
