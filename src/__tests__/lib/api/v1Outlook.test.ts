/**
 * `/api/v1/outlook` on the real migrations (Bun's in-memory SQLite): what's
 * stored becomes the Outlook, only the Viewer's own, for the Games filter
 * asked for, and the page says whether there's one to offer. Bun only.
 */

import { beforeAll, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import { DAY, NOW, ago, hoops, league, starter } from '../outlook/fixtures'
import type { CloudflareEnv } from '@/lib/db'
import type * as Db from '@/lib/db'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import type { Outlook } from '@/lib/outlook/outlook'
import type { TimelinePage } from '@/lib/timeline/read'
import { outlookSchema } from '@/lib/api/schemas'

const state = vi.hoisted(() => ({ db: null as unknown }))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: () => Promise.resolve(),
  isAdmin: () => false,
}))

const env = {
  DB: {},
  VIEWER_SYNC: {
    idFromName: (id: string) => id,
    get: () => ({
      start: () => Promise.resolve(),
      hitRate: () => Promise.resolve(0),
    }),
  },
} as unknown as CloudflareEnv

describe.skipIf(!isBun)('/api/v1/outlook', () => {
  let serveApiV1: typeof ServeApiV1
  const tokens: Record<string, string> = {}
  const get = async (path: string, who: string) => {
    const res = await serveApiV1(
      new Request(`https://sportsline.dev/api/v1${path}`, {
        headers: { authorization: `Bearer ${tokens[who]}` },
      }),
      env,
    )
    return { status: res.status, body: await res.json() }
  }
  const outlook = async (who: string, query = '') => {
    const { status, body } = await get(`/outlook${query}`, who)
    expect(status).toBe(200)
    expect(outlookSchema.parse(body)).toEqual(body)
    return body as Outlook
  }

  beforeAll(async () => {
    vi.useFakeTimers({ now: NOW, toFake: ['Date'] })
    const { sqlite, db } = await sqliteDb()
    state.db = db
    const run = (sql: string) => sqlite.run(sql)
    run(`INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES
      ('u1','A','a@example.com',1,0,0),('u2','B','b@example.com',1,0,0),('u3','C','c@example.com',1,0,0)`)
    run(`INSERT INTO teams (id, league, name, abbreviation) VALUES
      ('tm_BOS','nba','Boston Celtics','BOS'),('tm_NYK','nba','New York Knicks','NYK'),
      ('tm_COL','nhl','Colorado Avalanche','COL'),('tm_DAL','nhl','Dallas Stars','DAL')`)
    run(`INSERT INTO players (id, league, name, team_id, headshot_url) VALUES
      ('brunson','nba','Jalen Brunson','tm_NYK','https://example.com/b.png'),
      ('tatum','nba','Jayson Tatum','tm_BOS',NULL)`)
    const schema = await import('@/lib/db/schema')
    const d = db as never as {
      insert: (t: unknown) => { values: (v: unknown) => Promise<unknown> }
    }
    const row = (id: string, l: string, away: string, home: string) => ({
      id,
      league: l,
      sportsDay: DAY,
      startsAt: `${DAY}T23:30:00Z`,
      status: 'live',
      awayTeamId: away,
      homeTeamId: home,
      updatedAt: ago(1),
    })
    await d.insert(schema.games).values([
      {
        ...row('gm_nba', 'nba', 'tm_BOS', 'tm_NYK'),
        awayScore: 88,
        homeScore: 91,
        box: hoops({ tatum: [33, 19] }, { brunson: [32, 24] }),
      },
      {
        ...row('gm_nhl', 'nhl', 'tm_COL', 'tm_DAL'),
        awayScore: 2,
        homeScore: 1,
        box: null,
      },
    ])
    for (const viewerId of ['u1', 'u2'])
      await d.insert(schema.kalshiAccounts).values({
        viewerId,
        keyId: `key-${viewerId}`,
        keyType: 'rsa',
        keyCiphertext: 'x',
        keyIv: 'x',
        scopes: ['read'],
        status: 'ok',
        connectedAt: ago(600),
      })
    await d.insert(schema.kalshiMarkets).values(
      (
        [
          ['PTS-B', 'KXNBAPTS-1', 29.5],
          ['GAME-C', 'KXNHLGAME-1', null],
          ['GAME-N', 'KXNBAGAME-1', null],
        ] as const
      ).map(([ticker, eventTicker, floorStrike]) => ({
        ticker,
        eventTicker,
        title: ticker,
        yesBid: 0.4,
        yesAsk: 0.42,
        floorStrike,
        status: 'active',
        updatedAt: ago(1),
      })),
    )
    const prediction = (id: string, viewerId: string, kind: string) => ({
      id,
      viewerId,
      marketTicker: `M-${id}`,
      kind,
      side: 'yes',
      title: id,
      contracts: 100,
      cost: 20,
      status: 'open',
      openedAt: ago(300),
      updatedAt: ago(300),
    })
    await d
      .insert(schema.predictions)
      .values([
        prediction('u1~combo', 'u1', 'combo'),
        prediction('u2~other', 'u2', 'single'),
      ])
    const leg = (
      predictionId: string,
      position: number,
      marketTicker: string,
      eventTicker: string,
      over: object,
    ) => ({
      predictionId,
      position,
      marketTicker,
      eventTicker,
      side: 'yes',
      title: marketTicker,
      ...over,
    })
    await d.insert(schema.predictionLegs).values([
      leg('u1~combo', 0, 'PTS-B', 'KXNBAPTS-1', {
        gameId: 'gm_nba',
        playerId: 'brunson',
        teamId: 'tm_NYK',
      }),
      leg('u1~combo', 1, 'GAME-C', 'KXNHLGAME-1', {
        gameId: 'gm_nhl',
        teamId: 'tm_COL',
      }),
      leg('u2~other', 0, 'GAME-N', 'KXNBAGAME-1', {
        gameId: 'gm_nba',
        teamId: 'tm_NYK',
      }),
    ])
    await d.insert(schema.espnAccounts).values({
      viewerId: 'u1',
      swidCiphertext: 'x',
      swidIv: 'x',
      s2Ciphertext: 'x',
      s2Iv: 'x',
      status: 'ok',
      connectedAt: ago(600),
    })
    const l = league(
      'u1~fl_1',
      [],
      [starter('brunson', 'NYK', { name: 'Jalen Brunson', points: 40 })],
    )
    await d.insert(schema.fantasyLeagues).values({
      ...l,
      viewerId: 'u1',
      sport: 'basketball',
      leagueId: '1',
      season: 2027,
      name: 'Heroes',
    })
    // u3 follows only a Player, and has nothing linked.
    run(`INSERT INTO follows (viewer_id, kind, target, created_at) VALUES
      ('u1','player','brunson','')`)
    const { createToken } = await import('@/lib/agents/tokens')
    for (const id of ['u1', 'u2', 'u3'])
      tokens[id] = (
        await createToken(
          db as never,
          id,
          'iPhone',
          ['read'],
          new Date(),
          'device',
        )
      ).token
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
  })

  it('puts Predictions and Fantasy together from what’s stored', async () => {
    const { games, stakes } = await outlook('u1')
    expect(
      games.map((g) => g.lines.map((x) => [x.title, x.note, x.figure])),
    ).toEqual([
      [['Brunson', 'Combo and Opp. starter', '6 more']],
      [['Colorado win', 'Combo', 'Up 1']],
    ])
    expect(games[0].lines[0].subject.headshotUrl).toBe(
      'https://example.com/b.png',
    )
    expect(games[0].conflicts).toHaveLength(1)
    expect(stakes.map((s) => s.id)).toEqual(['u1~combo', 'u1~fl_1'])
  })

  it('is only ever the Viewer’s own', async () => {
    const { games, stakes } = await outlook('u2')
    expect(games.map((g) => g.lines.map((x) => x.title))).toEqual([
      ['New York win'],
    ])
    expect(stakes.map((s) => s.id)).toEqual(['u2~other'])
    expect(await outlook('u3')).toMatchObject({
      games: [],
      stakes: [],
      next: [],
    })
  })

  it('keeps to the Games the filter shows', async () => {
    const ids = async (scope: string) =>
      (await outlook('u1', `?scope=${scope}`)).games.map((g) => g.gameId)
    expect(await ids('all')).toEqual(['gm_nba', 'gm_nhl'])
    expect(await ids('league:nhl')).toEqual(['gm_nhl'])
    // A followed Player's Game is their Team's.
    expect(await ids('following')).toEqual(['gm_nba'])
  })

  it('refuses a Scope that isn’t a filter on Games', async () => {
    for (const scope of ['predictions', 'game:gm_nba', 'nonsense'])
      expect((await get(`/outlook?scope=${scope}`, 'u1')).status).toBe(400)
  })

  it('has the page say whether there’s one to offer', async () => {
    const page = async (who: string) => {
      const body = (await get('/timeline?scope=all', who)).body as TimelinePage
      return [body.hasStakes, body.hasOutlook]
    }
    expect(await page('u1')).toEqual([true, true])
    // A team to win names no Player: nothing for Mine to keep, but a need.
    expect(await page('u2')).toEqual([false, true])
    expect(await page('u3')).toEqual([false, false])
  })
})
