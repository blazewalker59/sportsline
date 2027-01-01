/**
 * Live Activities joined to the rest, on the real migrations: whose Games
 * they are, a LiveGame telling a LiveCard, Alerts for phones and browsers
 * side by side, and `/api/v1/live-activity`. Apple and the browsers' push
 * service are stand-ins. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { asWritten } from '../../helpers/asWritten'
import { memoryCtx } from '../../helpers/durable'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CardState } from '@/lib/liveCard/schema'
import type { CloudflareEnv, Database } from '@/lib/db'
import type { TimelineItem } from '@/lib/model/timeline'
import type { GameSnapshot, SourceItem } from '@/lib/model/types'
import type { TrackRequest } from '@/lib/live/LiveGame'
import type { LiveCard as LiveCardClass } from '@/lib/liveCard/LiveCard'
import { apnsConfig } from '@/lib/push/apns'
import { deliverAlerts } from '@/lib/push/deliver'
import { interestedIn } from '@/lib/liveCard/interest'
import { cardSender } from '@/lib/liveCard/send'
import { currentCardSchema } from '@/lib/liveCard/schema'
import { readStakes } from '@/lib/liveCard/stakes'
import { forgetSwitch } from '@/lib/liveCard/switch'
import { CardWatch, INTEREST_EVERY_MS } from '@/lib/liveCard/watch'

const state = vi.hoisted(() => ({ db: null as unknown }))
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
vi.mock('@/lib/ops/errors', () => ({ reportError: () => Promise.resolve() }))
vi.mock('@/lib/push/apnsToken', () => ({
  providerTokens: () => () => Promise.resolve('jwt'),
}))
vi.mock('@/lib/auth/server', () => ({
  getAuth: () => ({ api: { getSession: () => Promise.resolve(null) } }),
}))

const NOW = Date.parse('2026-12-27T18:00:00.000Z')
const DEVICE = 'ab'.repeat(32)
const START = 'cd'.repeat(40)
const UPDATE = 'ef'.repeat(40)
const WEB = 'https://web.push.apple.com/browser'

const tracked: TrackRequest = {
  gameId: 'gm_1',
  league: 'nfl',
  sourceGameId: 's1',
  sportsDay: '2026-12-27',
  awayTeam: {
    id: 'tm_a',
    abbreviation: 'BUF',
    logoUrl: null,
    name: 'Buffalo Bills',
  },
  homeTeam: {
    id: 'tm_h',
    abbreviation: 'KC',
    logoUrl: null,
    name: 'Kansas City Chiefs',
  },
}
const snap = (over: Partial<GameSnapshot> = {}): GameSnapshot =>
  ({
    league: 'nfl',
    sourceGameId: 's1',
    status: 'live',
    startsAt: '2026-12-27T18:00:00.000Z',
    sportsDay: '2026-12-27',
    away: {},
    home: {},
    score: { away: 0, home: 0 },
    situation: { segmentLabel: 'Q1 9:00', detail: null },
    items: [
      { kind: 'play', sequence: 1, description: 'Kickoff' } as SourceItem,
    ],
    box: null,
    ...over,
  }) as GameSnapshot

describe.skipIf(!isBun)('Live Activities, joined up', () => {
  let sqlite: Awaited<ReturnType<typeof sqliteDb>>['sqlite']
  let db: Database
  let env: CloudflareEnv
  let ctx: ReturnType<typeof memoryCtx>
  let card: LiveCardClass
  let sent: Array<{
    url: string
    type: string | undefined
    aps: {
      event?: string
      alert?: unknown
      'content-state'?: unknown
      attributes?: { cardId: string }
    } | null
  }>
  let rpc: { fails: number; calls: Array<string> }
  let phone: { id: string; token: string }

  const call = async (
    path: string,
    body?: unknown,
    token = phone.token,
    build = '100',
  ) => {
    const { serveApiV1 } = await import('@/lib/api/v1')
    return serveApiV1(
      new Request(`https://sportsline.dev/api/v1${path}`, {
        method: body === undefined ? 'GET' : 'POST',
        headers: {
          authorization: `Bearer ${token}`,
          'idempotency-key': crypto.randomUUID(),
          'user-agent': `Sportsline/${build} CFNetwork/3896 Darwin/27.4.0`,
        },
        body: body === undefined ? undefined : JSON.stringify(body),
      }),
      env,
    )
  }
  const register = (over: Record<string, unknown> = {}) =>
    call('/live-activity/phone', {
      environment: 'production',
      startToken: START.toUpperCase(),
      frequentUpdates: true,
      ios: 18,
      ...over,
    })
  const alertsOn = () =>
    call('/alerts/phone', { token: DEVICE, environment: 'production' })
  const phones = () =>
    sqlite.query('SELECT token_id FROM live_activity_phones').all()
  const pushed = () =>
    sent.map((s) => (s.url === WEB ? 'web' : (s.aps?.event ?? 'ordinary')))
  const pass = async (ms: number) => {
    const until = Date.now() + ms
    for (;;) {
      const at = await ctx.storage.getAlarm()
      if (at === null || at > until) break
      vi.setSystemTime(Math.max(at, Date.now()))
      await ctx.storage.deleteAlarm()
      await card.alarm()
    }
    vi.setSystemTime(until)
  }
  const watch = () =>
    new CardWatch(memoryCtx().storage as unknown as DurableObjectStorage, env)
  /** A followed Game with a proven card. */
  const up = async (w = watch()) => {
    await alertsOn()
    await register()
    sqlite.run(
      "INSERT INTO follows (viewer_id,kind,target,created_at) VALUES ('u1','team','tm_a','x')",
    )
    await w.tell(tracked, snap())
    await pass(5_000)
    const id = sent.at(-1)!.aps!.attributes!.cardId
    expect(
      (await call(`/live-activity/cards/${id}`, { updateToken: UPDATE }))
        .status,
    ).toBe(204)
    await pass(15_000)
    return { id, w }
  }
  const touchdown = (): TimelineItem =>
    ({
      kind: 'play',
      id: 'it_1',
      gameId: 'gm_1',
      league: 'nfl',
      sportsDay: '2026-12-27',
      occurredAt: new Date().toISOString(),
      segmentLabel: 'Q1 8:00',
      status: 'active',
      significance: 'scoring',
      playType: 'touchdown',
      description: 'Allen 12 yard run',
      side: 'away',
      score: { away: 7, home: 0 },
      scoringTeam: tracked.awayTeam,
      awayTeam: tracked.awayTeam,
      homeTeam: tracked.homeTeam,
      players: [],
      detail: null,
    }) as unknown as TimelineItem
  const deliver = (ready?: Promise<unknown>) =>
    deliverAlerts(
      db,
      {
        web: null,
        phone: {
          config: apnsConfig(env)!,
          token: () => Promise.resolve('jwt'),
        },
        cards: cardSender(env, db, ready),
      },
      [touchdown()],
      () => Promise.resolve(true),
    )

  beforeEach(async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(NOW)
    vi.spyOn(console, 'log').mockImplementation(() => undefined)
    vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    const opened = await sqliteDb()
    sqlite = opened.sqlite
    db = opened.db as unknown as Database
    state.db = db
    sqlite.run('PRAGMA foreign_keys = ON')
    for (const u of ['u1', 'u2'])
      sqlite.run(
        `INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('${u}','V','${u}@example.com',1,0,0)`,
      )
    sqlite.run(
      "INSERT INTO teams (id,league,name,abbreviation) VALUES ('tm_a','nfl','Buffalo Bills','BUF'),('tm_h','nfl','Kansas City Chiefs','KC')",
    )
    sqlite.run(
      "INSERT INTO games (id,league,sports_day,starts_at,status,away_team_id,home_team_id,away_score,home_score,updated_at) VALUES ('gm_1','nfl','2026-12-27','2026-12-27T18:00:00Z','live','tm_a','tm_h',0,0,'x')",
    )
    sqlite.run("INSERT INTO live_activity_switch VALUES ('u1','x')")
    forgetSwitch()
    sent = []
    vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
      const headers = init.headers as Record<string, string>
      sent.push({
        url,
        type: headers['apns-push-type'],
        aps:
          typeof init.body === 'string'
            ? (JSON.parse(init.body) as { aps: never }).aps
            : null,
      })
      return Promise.resolve(new Response(null, { status: 200 }))
    })
    ctx = memoryCtx()
    rpc = { fails: 0, calls: [] }
    const { LiveCard } = await import('@/lib/liveCard/LiveCard')
    env = {
      DB: {},
      IOS_APP_IDS: 'V9VDN6JF7R.dev.sportsline.phone',
      APNS_KEY_ID: 'KEY1234567',
      APNS_PRIVATE_KEY: 'p8',
      VIEWER_SYNC: {
        idFromName: (id: string) => id,
        get: () => ({ hitRate: () => Promise.resolve(0) }),
      },
      LIVE_CARD: {
        idFromName: (id: string) => id,
        get: () =>
          new Proxy(card, {
            get(target, name: 'moment') {
              const method = target[name].bind(target) as (
                ...args: Array<unknown>
              ) => unknown
              return (...args: Array<unknown>) => {
                rpc.calls.push(name)
                if (rpc.fails > 0) {
                  rpc.fails--
                  return Promise.reject(new Error('Durable Object reset'))
                }
                return method(...args)
              }
            },
          }),
      },
    } as unknown as CloudflareEnv
    card = new LiveCard(ctx as unknown as DurableObjectState, env)
    const { createToken } = await import('@/lib/agents/tokens')
    phone = await createToken(db, 'u1', 'Phone', ['read'], new Date(), 'device')
  })
  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  describe('/api/v1/live-activity', () => {
    const status = async (token?: string) => {
      const res = await call(
        '/live-activity?environment=production',
        undefined,
        token,
      )
      expect(res.status).toBe(200)
      return currentCardSchema.parse(await res.json())
    }
    const nothing = {
      cardId: null,
      timestamp: null,
      state: null,
      canShow: [],
    }

    it('keeps a phone only while its Alerts are on', async () => {
      const refused = await register()
      expect(await refused.json()).toEqual({ available: true, on: false })
      expect(phones()).toEqual([])
      await alertsOn()
      expect(await (await register()).json()).toEqual({
        available: true,
        on: true,
      })
      expect(await status()).toEqual({ available: true, on: true, ...nothing })
      expect((await call('/alerts/phone/remove', {})).status).toBe(204)
      expect(phones()).toEqual([])
      expect(await status()).toEqual({ available: true, on: false, ...nothing })
    })

    it('isn’t available with the switch off, or for someone else', async () => {
      const { createToken } = await import('@/lib/agents/tokens')
      const other = await createToken(
        db,
        'u2',
        'Phone',
        ['read'],
        new Date(),
        'device',
      )
      expect((await status(other.token)).available).toBe(false)
      sqlite.run('DELETE FROM live_activity_switch')
      forgetSwitch()
      await alertsOn()
      expect(await (await register()).json()).toEqual({
        available: false,
        on: false,
      })
      expect(phones()).toEqual([])
    })

    it('refuses what isn’t a token, and an Agent', async () => {
      await alertsOn()
      for (const startToken of ['', 'zz'.repeat(40), 'ab', 'a'.repeat(81)])
        expect((await register({ startToken })).status).toBe(400)
      expect((await register({ environment: 'development' })).status).toBe(400)
      expect((await register({ ios: '18' })).status).toBe(400)
      const { createToken } = await import('@/lib/agents/tokens')
      const agent = await createToken(
        db,
        'u1',
        'Bot',
        ['read'],
        new Date(),
        'agent',
      )
      expect(
        (await call('/live-activity/phone/remove', {}, agent.token)).status,
      ).toBe(403)
    })

    it('says what card should be up, and 410 for any other', async () => {
      const { id } = await up()
      expect(await status()).toMatchObject({
        on: true,
        cardId: id,
        state: { games: [{ id: 'gm_1' }] },
      })
      expect(
        (await call('/live-activity/cards/another', { updateToken: UPDATE }))
          .status,
      ).toBe(410)
      const gone = await call(`/live-activity/cards/${id}/remove`, {
        reason: 'dismissed',
      })
      expect(gone.status).toBe(204)
      expect((await status()).cardId).toBeNull()
      expect(
        (await call(`/live-activity/cards/${id}/remove`, { reason: 'ended' }))
          .status,
      ).toBe(204)
    })

    it('gives a Game one more card when an app update took its first', async () => {
      const { id, w } = await up()
      const starts = () => pushed().filter((e) => e === 'start').length
      await call(
        `/live-activity/cards/${id}/remove`,
        { reason: 'dismissed' },
        phone.token,
        '200',
      )
      for (let i = 0; i < 8; i++) {
        await w.tell(tracked, snap())
        await pass(5 * 60_000)
      }
      expect(starts()).toBe(2)
    })

    it('sends a void Leg only to an app that says it can draw one', async () => {
      const { w } = await up()
      sqlite.run(
        "INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('u1~pr_v','u1','V','combo','yes','C',10,5,'open','x','x')",
      )
      sqlite.run(
        "INSERT INTO kalshi_markets (ticker,event_ticker,title,status,result,settlement_value,updated_at) VALUES ('TV','E','t','finalized','scalar',0.71,'x')",
      )
      sqlite.run(
        "INSERT INTO prediction_legs (prediction_id,position,market_ticker,event_ticker,side,title,game_id) VALUES ('u1~pr_v',0,'TV','KXNFLRECYDS-1','yes','Al Dawes: 50+ receiving yards','gm_1')",
      )
      const shown = async () => {
        await w.tell(tracked, snap())
        await pass(3 * 60_000)
        const drawn = sent.at(-1)!.aps!['content-state'] as CardState
        return drawn.stakes.find((s) => s.kind === 'prediction')
      }
      expect(await shown()).toMatchObject({
        value: '71%',
        legs: [{ state: 'paused' }],
      })
      expect((await register({ revision: 4 })).status).toBe(200)
      expect(await shown()).toMatchObject({ legs: [{ state: 'void' }] })
      // An older app again: it says nothing.
      await register()
      expect(await shown()).toMatchObject({ legs: [{ state: 'paused' }] })
    })

    describe('show', () => {
      const show = (over: object = {}, token = phone.token) =>
        call(
          '/live-activity/show',
          { environment: 'production', ...over },
          token,
        )
      const shown = async (over?: object) => {
        const res = await show(over)
        expect(res.status).toBe(200)
        return currentCardSchema.parse(await res.json())
      }

      it('brings back a swiped card, and lights it once it’s proven', async () => {
        const { id } = await up()
        await call(`/live-activity/cards/${id}/remove`, { reason: 'dismissed' })
        expect(await status()).toMatchObject({
          cardId: null,
          canShow: ['gm_1'],
        })
        const before = sent.length
        const got = await shown({ gameId: 'gm_1' })
        expect(got).toMatchObject({
          on: true,
          state: { games: [{ id: 'gm_1' }] },
        })
        expect(got.cardId).not.toBe(id)
        expect(await status()).toEqual(got)
        expect(sent.length).toBe(before)
        await call(`/live-activity/cards/${got.cardId}`, {
          updateToken: UPDATE,
        })
        await deliver()
        expect(pushed().slice(before)).toEqual(['update'])
      })

      it('has nothing for a phone that isn’t registered, or no Game', async () => {
        expect(await shown()).toEqual({
          available: true,
          on: false,
          ...nothing,
        })
        await alertsOn()
        await register()
        expect(await shown()).toEqual({ available: true, on: true, ...nothing })
        expect((await show({ environment: 'development' })).status).toBe(400)
        expect((await show({ gameId: '' })).status).toBe(400)
      })

      it('is this phone’s own, and an Agent can’t', async () => {
        await up()
        const { createToken } = await import('@/lib/agents/tokens')
        const other = await createToken(
          db,
          'u2',
          'P',
          ['read'],
          new Date(),
          'device',
        )
        const before = sent.length
        expect(
          await (await show({ gameId: 'gm_1' }, other.token)).json(),
        ).toEqual({ available: false, on: false, ...nothing })
        const agent = await createToken(
          db,
          'u1',
          'Bot',
          ['read'],
          new Date(),
          'agent',
        )
        expect((await show({}, agent.token)).status).toBe(403)
        expect(sent.length).toBe(before)
      })

      it('answers 429 past ten an hour', async () => {
        await up()
        for (let i = 0; i < 10; i++) {
          await shown()
          await pass(31_000)
        }
        const res = await show()
        expect(res.status).toBe(429)
        expect(Number(res.headers.get('retry-after'))).toBeGreaterThan(3_000)
      })
    })

    it('ends the card at sign-out', async () => {
      await up()
      expect((await call('/sign-out', {})).status).toBe(204)
      expect(phones()).toEqual([])
      expect(pushed().at(-1)).toBe('end')
    })
  })

  describe('whose Game it is', () => {
    const who = () =>
      interestedIn(db, { id: 'gm_1', teamIds: ['tm_a', 'tm_h'] })
    beforeEach(async () => {
      await alertsOn()
      await register()
    })

    it('a followed Team, an own Starter, an open Prediction', async () => {
      expect((await who()).size).toBe(0)
      sqlite.run(
        "INSERT INTO follows (viewer_id,kind,target,created_at) VALUES ('u1','team','tm_h','x')",
      )
      sqlite.run(
        "INSERT INTO players (id,league,name,team_id) VALUES ('pl_1','nfl','Josh Allen','tm_a')",
      )
      sqlite.run(
        "INSERT INTO fantasy_leagues (id,viewer_id,provider,sport,league_id,season,name,enabled,updated_at) VALUES ('u1~fl_1','u1','espn','nfl','1',2026,'L',1,'x')",
      )
      sqlite.run(
        "INSERT INTO fantasy_players (league_row_id,espn_id,player_id,side,starter) VALUES ('u1~fl_1',1,'pl_1','mine',1)",
      )
      expect(await who()).toEqual(
        new Map([['u1', { prediction: false, starters: 1, followed: true }]]),
      )
      sqlite.run("UPDATE fantasy_players SET side = 'opponent'")
      expect((await who()).get('u1')?.starters).toBe(0)
      sqlite.run(
        "INSERT INTO alert_settings (viewer_id,following,predictions,fantasy) VALUES ('u1','off','key','key')",
      )
      expect((await who()).size).toBe(0)
    })

    it('not a League Follow, nor anyone switched off', async () => {
      sqlite.run(
        "INSERT INTO follows (viewer_id,kind,target,created_at) VALUES ('u1','league','nfl','x')",
      )
      expect((await who()).size).toBe(0)
      sqlite.run(
        "INSERT INTO follows (viewer_id,kind,target,created_at) VALUES ('u1','team','tm_a','x')",
      )
      expect((await who()).size).toBe(1)
      sqlite.run('DELETE FROM live_activity_switch')
      forgetSwitch()
      expect((await who()).size).toBe(0)
    })

    it('reads a Prediction without its dollars', async () => {
      sqlite.run(
        "INSERT INTO kalshi_markets (ticker,event_ticker,title,status,yes_bid,yes_ask,updated_at) VALUES ('T1','E1','Bills','active',0.8,0.82,'x')",
      )
      sqlite.run(
        "INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('u1~pr_1','u1','T1','single','yes','Bills win',10,6.5,'open','x','x')",
      )
      sqlite.run(
        "INSERT INTO prediction_legs (prediction_id,position,market_ticker,event_ticker,side,title,game_id,team_id) VALUES ('u1~pr_1',0,'T1','KXNFLGAME-26DEC27BUFKC','yes','Buffalo wins','gm_1','tm_a')",
      )
      expect((await who()).get('u1')?.prediction).toBe(true)
      expect(
        await readStakes(db, 'u1', {
          id: 'gm_1',
          teamIds: ['tm_a', 'tm_h'],
          league: 'nfl',
        }),
      ).toEqual([
        {
          kind: 'prediction',
          name: 'Bills win',
          versus: null,
          mine: null,
          theirs: null,
          value: '81%',
          url: '/?scope=predictions&prediction=u1~pr_1',
          legs: [
            {
              name: 'Bills',
              stat: 'win',
              now: null,
              target: null,
              chance: 81,
              state: 'open',
            },
          ],
          moreLegs: 0,
        },
      ])
      expect(
        await readStakes(db, 'u2', {
          id: 'gm_1',
          teamIds: ['tm_a'],
          league: 'nfl',
        }),
      ).toEqual([])
    })

    it('reads a Combo Leg by Leg, and a Matchup’s Starters', async () => {
      const row = (id: string, name: string, values: Array<string>) => ({
        player: { id, name },
        note: null,
        sub: false,
        values,
      })
      const box = (yards: string) =>
        JSON.stringify({
          linescore: {},
          tables: [
            {
              side: 'away',
              title: 'BUF Receiving',
              columns: ['REC', 'YDS', 'TD'],
              rows: [
                row('pl_a', 'Dan Adler', ['5', yards, '1']),
                row('pl_m', 'Joe Marlow', ['1', '9', '0']),
              ],
            },
          ],
        })
      const setBox = (yards: string) =>
        sqlite.run(`UPDATE games SET box = '${box(yards)}' WHERE id = 'gm_1'`)
      setBox('50')
      const market = async (id: string, status: string, result = '') => {
        await asWritten(db)
        sqlite.run(
          `INSERT OR REPLACE INTO kalshi_markets (ticker,event_ticker,title,status,result,yes_bid,yes_ask,floor_strike,updated_at) VALUES ('${id}','E','t','${status}','${result}',0.5,0.6,49.5,'x')`,
        )
      }
      sqlite.run(
        "INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('u1~pr_c','u1','C','combo','yes','Combo',10,6.5,'open','x','x')",
      )
      for (const [i, id, name] of [
        [0, 'a', 'Dan Adler'],
        [1, 'm', 'Joe Marlow'],
        [2, 'd', 'Al Dawes'],
      ] as const) {
        sqlite.run(
          `INSERT INTO players (id,league,name,team_id) VALUES ('pl_${id}','nfl','${name}','tm_a')`,
        )
        await market(`T${id}`, id === 'd' ? 'inactive' : 'active')
        sqlite.run(
          `INSERT INTO prediction_legs (prediction_id,position,market_ticker,event_ticker,side,title,game_id,team_id,player_id) VALUES ('u1~pr_c',${i},'T${id}','KXNFLRECYDS-1','yes','${name}: 50+ receiving yards','gm_1','tm_a','pl_${id}')`,
        )
      }
      const starter = (id: string, name: string) => ({
        playerId: id,
        name,
        teamId: 'tm_a',
        starter: true,
        points: 11.04,
      })
      const matchup = JSON.stringify({
        mine: {
          name: 'Team Alpha',
          score: 11,
          lineup: [starter('pl_a', 'Dan Adler'), starter('pl_d', 'Al Dawes')],
        },
        opponent: null,
      })
      sqlite.run(
        `INSERT INTO fantasy_leagues (id,viewer_id,provider,sport,league_id,season,name,enabled,matchup,updated_at) VALUES ('u1~fl_1','u1','espn','football','1',2026,'L',1,'${matchup}','x')`,
      )
      const read = async () => {
        const [fantasy, prediction] = await readStakes(db, 'u1', {
          id: 'gm_1',
          teamIds: ['tm_a', 'tm_h'],
          league: 'nfl',
        })
        return { fantasy, prediction, legs: prediction.legs! }
      }
      const first = await read()
      expect(first.fantasy.starters).toEqual([
        { name: 'Adler', line: '5 REC 50 YDS 1 TD', points: '11.0' },
      ])
      expect(first.legs).toEqual([
        {
          name: 'Adler',
          stat: 'rec yds',
          now: 50,
          target: 50,
          chance: null,
          state: 'hit',
        },
        {
          name: 'Marlow',
          stat: 'rec yds',
          now: 9,
          target: 50,
          chance: 55,
          state: 'open',
        },
        {
          name: 'Dawes',
          stat: 'rec yds',
          now: null,
          target: 50,
          chance: null,
          state: 'paused',
        },
      ])
      expect(first.prediction.value).toBeNull()
      // A loss of yards takes the Leg back, and Dawes's market is on again.
      setBox('47')
      await market('Td', 'active')
      const second = await read()
      expect(second.legs.map((l) => l.state)).toEqual(['open', 'open', 'open'])
      expect(second.prediction.value).toBe('17%')
      // Settled is settled, whatever the count says.
      await market('Ta', 'finalized', 'yes')
      const third = await read()
      expect(third.legs[0]).toMatchObject({ now: 47, state: 'hit' })
      expect(third.prediction.value).toBe('30%')
      // Over, short, and Kalshi hasn't said: shown, and nothing recorded.
      sqlite.run("UPDATE games SET status = 'final' WHERE id = 'gm_1'")
      await market('Tm', 'closed')
      await market('Td', 'inactive')
      const recorded = async () => {
        await asWritten(db)
        return JSON.stringify([
          sqlite.query('SELECT * FROM predictions').all(),
          sqlite.query('SELECT * FROM prediction_legs').all(),
          sqlite.query('SELECT * FROM kalshi_markets').all(),
        ])
      }
      const before = await recorded()
      const over = await read()
      expect(over.legs.map((l) => l.state)).toEqual(['hit', 'missed', 'paused'])
      expect(over.prediction.value).toBeNull()
      expect(await recorded()).toBe(before)
      // Settled in between: its value counts in the Combo's, not its last price.
      sqlite.run("UPDATE games SET status = 'live' WHERE id = 'gm_1'")
      await market('Tm', 'active')
      sqlite.run(
        "UPDATE kalshi_markets SET status = 'finalized', result = 'scalar', yes_bid = 0, yes_ask = 1, last_price = 0.2, settlement_value = 0.71 WHERE ticker = 'Td'",
      )
      const between = await read()
      expect(between.legs.map((l) => l.state)).toEqual(['hit', 'open', 'void'])
      expect(between.prediction.value).toBe('39%')
    })
  })

  describe('a LiveGame', () => {
    it('tells a card what changed, not every poll', async () => {
      const { w } = await up()
      const told = () => rpc.calls.filter((c) => c === 'game').length
      const before = told()
      for (let i = 0; i < 10; i++) {
        await w.tell(tracked, snap())
        vi.setSystemTime(Date.now() + 1_000)
      }
      expect(told()).toBe(before)
      await w.tell(tracked, snap({ score: { away: 7, home: 0 } }))
      expect(told()).toBe(before + 1)
      vi.setSystemTime(Date.now() + 150_000)
      await w.tell(tracked, snap({ score: { away: 7, home: 0 } }))
      expect(told()).toBe(before + 2)
    })

    it('tells it again next poll when it couldn’t', async () => {
      const { w } = await up()
      rpc.fails = 2
      await w.tell(tracked, snap({ score: { away: 7, home: 0 } }))
      rpc.calls = []
      await w.tell(tracked, snap({ score: { away: 7, home: 0 } }))
      expect(rpc.calls).toEqual(['game'])
    })

    it('says when a Game is no longer theirs', async () => {
      const { w } = await up()
      sqlite.run('DELETE FROM follows')
      vi.setSystemTime(Date.now() + INTEREST_EVERY_MS)
      await w.tell(tracked, snap())
      await pass(5_000)
      expect(pushed().at(-1)).toBe('end')
    })

    it('asks nobody about a Game that isn’t on', async () => {
      await alertsOn()
      await register()
      rpc.calls = []
      await watch().tell(tracked, snap({ status: 'final' }))
      await watch().tell(tracked, snap({ status: 'scheduled' }))
      expect(rpc.calls).toEqual([])
    })

    it('never fails a poll', async () => {
      sqlite.run('DROP TABLE live_activity_phones')
      await expect(watch().tell(tracked, snap())).resolves.toBeUndefined()
      await expect(
        new CardWatch(
          memoryCtx().storage as unknown as DurableObjectStorage,
          {} as CloudflareEnv,
        ).tell(tracked, snap()),
      ).resolves.toBeUndefined()
    })
  })

  describe('an Alert', () => {
    it('lights the card, with the new score even when that’s slow to arrive', async () => {
      const { w } = await up()
      sent = []
      const ready = new Promise<void>((resolve) =>
        setTimeout(resolve, 20),
      ).then(() => w.tell(tracked, snap({ score: { away: 7, home: 0 } })))
      expect(await deliver(ready)).toEqual({ sent: 1, pruned: 0 })
      expect(pushed()).toEqual(['update'])
      expect(sent[0].aps).toMatchObject({
        'content-state': { games: [{ away: { score: 7 } }] },
      })
      expect(sent[0].aps?.alert).toBeDefined()
    })

    it('still goes to every browser, and other phones as before', async () => {
      await up()
      sqlite.run(
        `INSERT INTO push_subscriptions (endpoint,viewer_id,p256dh,auth,created_at) VALUES ('apns:production:${'99'.repeat(32)}','u1','','','x')`,
      )
      sent = []
      await deliver()
      expect(pushed().sort()).toEqual(['ordinary', 'update'])
    })

    it('is ordinary when the LiveCard can’t be reached, after one more try', async () => {
      await up()
      sent = []
      rpc.fails = 2
      expect(await deliver()).toEqual({ sent: 1, pruned: 0 })
      expect(pushed()).toEqual(['ordinary'])
      rpc.fails = 1
      sent = []
      await deliver()
      expect(pushed()).toEqual(['update'])
    })

    it('never asks a LiveCard with the switch off or no phone', async () => {
      await alertsOn()
      sqlite.run(
        "INSERT INTO follows (viewer_id,kind,target,created_at) VALUES ('u1','team','tm_a','x')",
      )
      rpc.calls = []
      await deliver()
      expect(rpc.calls).toEqual([])
      expect(pushed()).toEqual(['ordinary'])
      await register()
      sqlite.run('DELETE FROM live_activity_switch')
      forgetSwitch()
      rpc.calls = []
      await deliver()
      expect(rpc.calls).toEqual([])
      expect(pushed()).toEqual(['ordinary', 'ordinary'])
    })
  })
})
