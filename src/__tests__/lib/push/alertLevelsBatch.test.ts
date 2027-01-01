/**
 * One delivery reads its recipients' Alert levels a stage at a time (each
 * Starter's, Prediction's and Follow's Viewers together, 80 a statement)
 * rather than one Viewer at a time, and Alerts exactly whom it did: the
 * same devices, in the same order, for the same reasons, with the same
 * allowances asked and the same dead devices pruned. On the real
 * migrations; Web Push a stand-in. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { Database } from '@/lib/db'
import type { TimelineItem } from '@/lib/model/timeline'
import { deliverAlerts } from '@/lib/push/deliver'

const sent = vi.hoisted(() => [] as Array<{ endpoint: string; body: string }>)
vi.mock('@/lib/push/webpush', () => ({
  sendPush: (device: { endpoint: string }, body: string) => {
    sent.push({ endpoint: device.endpoint, body })
    // Every seventh device has gone away since it subscribed.
    return Promise.resolve(
      device.endpoint.endsWith('7') ? ('gone' as const) : ('sent' as const),
    )
  },
}))

const KEYS = {
  web: { publicKey: 'pub', privateJwk: '{}', subject: 'x' },
  phone: null,
}

function touchdown(id: string): TimelineItem {
  return {
    id,
    gameId: 'g1',
    league: 'nfl',
    sportsDay: '2026-10-01',
    kind: 'play',
    side: 'away',
    sequence: 1,
    occurredAt: new Date().toISOString(),
    segmentLabel: 'Q4 1:42',
    score: { away: 24, home: 17 },
    awayTeam: { id: 'a', abbreviation: 'PIT', logoUrl: null },
    homeTeam: { id: 'h', abbreviation: 'CLE', logoUrl: null },
    description: 'A.Rodgers pass short right to P.Freiermuth, TOUCHDOWN.',
    playType: 'Passing Touchdown',
    significance: 'scoring',
    milestone: null,
    status: 'active',
    revisedAt: null,
    overturnOf: null,
    headline: null,
    summary: null,
    players: [{ id: 'pl_1', name: 'Pat Freiermuth', role: 'receiver' }],
    detail: null,
  }
}

/**
 * Viewer i's setup: every one follows the scoring Team; some have a
 * Starter in the play (theirs or their opponent's), some an open
 * Prediction on the Game; some have changed their levels; every tenth has
 * a second device.
 */
const setup = (i: number) => ({
  followingOff: i % 7 === 1,
  predictionScores: i % 5 === 2,
  fantasyOff: i % 6 === 3,
  fantasyMine: i % 11 === 4,
  predicting: i % 3 === 0,
  starter: i % 4 === 0 ? 'mine' : i % 4 === 1 ? 'opponent' : null,
  devices:
    i % 10 === 0
      ? [`https://push/${i}`, `https://push/${i}-b`]
      : [`https://push/${i}`],
})

/** Who hears about the touchdown and why, by the delivery rules. */
function expectedReason(i: number): string | null {
  const v = setup(i)
  const fantasyLevel = v.fantasyOff ? 'off' : v.fantasyMine ? 'mine' : 'key'
  if (
    v.starter &&
    fantasyLevel !== 'off' &&
    !(fantasyLevel === 'mine' && v.starter === 'opponent')
  )
    return 'fantasy'
  if (v.predicting && v.predictionScores) return 'prediction'
  return v.followingOff ? null : 'following'
}

describe.skipIf(!isBun)('Alert levels, a stage at a time', () => {
  let db: Database
  let sqlite: {
    run: (sql: string) => void
    prepare: (sql: string) => unknown
    query: (sql: string) => { get: () => unknown }
  }

  async function seed(viewers: number) {
    const fresh = await sqliteDb()
    db = fresh.db as unknown as Database
    sqlite = fresh.sqlite as never
    for (let i = 0; i < viewers; i++) {
      const v = setup(i)
      sqlite.run(
        `INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u${i}','V','v${i}@example.com',1,0,0)`,
      )
      for (const endpoint of v.devices)
        sqlite.run(
          `INSERT INTO push_subscriptions (endpoint, viewer_id, p256dh, auth, created_at) VALUES ('${endpoint}','u${i}','k','a','')`,
        )
      sqlite.run(
        `INSERT INTO follows (viewer_id, kind, target, created_at) VALUES ('u${i}','team','a','')`,
      )
      if (v.followingOff || v.predictionScores || v.fantasyOff || v.fantasyMine)
        sqlite.run(
          `INSERT INTO alert_settings (viewer_id, following, predictions, fantasy) VALUES ('u${i}','${v.followingOff ? 'off' : 'scores'}','${v.predictionScores ? 'scores' : 'key'}','${v.fantasyOff ? 'off' : v.fantasyMine ? 'mine' : 'key'}')`,
        )
      if (v.predicting) {
        sqlite.run(`INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at)
          VALUES ('u${i}~p${i}','u${i}','T${i}','single','yes','PIT win',10,5,'open','2026-10-01T16:00:00Z','x')`)
        sqlite.run(`INSERT INTO prediction_legs (prediction_id,position,market_ticker,event_ticker,side,title,game_id)
          VALUES ('u${i}~p${i}',0,'T${i}','E${i}','yes','PIT win','g1')`)
      }
      if (v.starter) {
        sqlite.run(`INSERT INTO fantasy_leagues (id, viewer_id, sport, league_id, season, name, enabled, matchup, updated_at)
          VALUES ('u${i}~fl${i}','u${i}','football','L${i}',2026,'League ${i}',1,NULL,'')`)
        sqlite.run(
          `INSERT INTO fantasy_players (league_row_id, espn_id, side, player_id, starter) VALUES ('u${i}~fl${i}',1,'${v.starter}','pl_1',1)`,
        )
      }
    }
  }

  /** Statements reading Alert levels while `run` runs. */
  async function levelReads(run: () => Promise<unknown>) {
    let reads = 0
    const prepare = sqlite.prepare.bind(sqlite)
    const spy = vi.spyOn(sqlite, 'prepare').mockImplementation(((
      sql: string,
    ) => {
      if (/from "alert_settings"/i.test(sql)) reads++
      return prepare(sql)
    }) as never)
    try {
      return { result: await run(), reads }
    } finally {
      spy.mockRestore()
    }
  }

  beforeEach(() => {
    sent.length = 0
  })

  it.each([
    // [Viewers, level statements: one a stage per 80 new Viewers]
    [0, 0],
    [1, 1], // a Starter: the fantasy stage reads them, later stages reuse
    [80, 3], // Starters 40, then Predictors 14 new, then Followers 26 new
    [81, 3],
    [250, 5], // Starters 126 → 2, Predictors 42 new → 1, Followers 82 new → 2
  ])(
    'Alerts %i Viewers as the rules say, reading levels in %i statements',
    async (viewers, statements) => {
      await seed(viewers)
      const allowed: Array<string> = []
      const { result, reads } = await levelReads(() =>
        deliverAlerts(db, KEYS, [touchdown('g1~play:1')], (viewerId) => {
          allowed.push(viewerId)
          return Promise.resolve(true)
        }),
      )
      const expected = Array.from({ length: viewers }, (_, i) => i).flatMap(
        (i) => {
          const reason = expectedReason(i)
          return reason
            ? setup(i).devices.map((endpoint) => ({ endpoint, reason }))
            : []
        },
      )
      // Each source opens its own view: a Matchup, a Prediction or the Game.
      const got = sent.map((s) => {
        const { url } = JSON.parse(s.body) as { url: string }
        return {
          endpoint: s.endpoint,
          reason: url.startsWith('/?scope=fantasy')
            ? 'fantasy'
            : url.startsWith('/?scope=predictions')
              ? 'prediction'
              : 'following',
        }
      })
      const byEndpoint = (a: { endpoint: string }, b: { endpoint: string }) =>
        a.endpoint.localeCompare(b.endpoint)
      expect([...got].sort(byEndpoint)).toEqual([...expected].sort(byEndpoint))
      // The most personal source first: Starters, then Predictions, then
      // Follows, each Viewer asked about once, however many devices.
      const rank = { fantasy: 0, prediction: 1, following: 2 } as const
      const ranks = got.map((g) => rank[g.reason as keyof typeof rank])
      expect(ranks).toEqual([...ranks].sort((a, b) => a - b))
      expect(allowed).toEqual([
        ...new Set(got.map((g) => `u${/push\/(\d+)/.exec(g.endpoint)![1]}`)),
      ])
      const gone = got.filter((g) => g.endpoint.endsWith('7')).length
      expect(result).toEqual({ sent: got.length - gone, pruned: gone })
      expect(reads).toBe(statements)
    },
  )

  it('reads each Viewer’s levels once across a burst of items', async () => {
    await seed(81)
    const { reads } = await levelReads(() =>
      deliverAlerts(
        db,
        KEYS,
        [touchdown('g1~play:1'), touchdown('g1~play:2')],
        () => Promise.resolve(true),
      ),
    )
    // The second item's recipients are all read already.
    expect(reads).toBe(3)
  })

  it('fails the delivery when levels can’t be read, sending nothing', async () => {
    await seed(5)
    const prepare = sqlite.prepare.bind(sqlite)
    const spy = vi.spyOn(sqlite, 'prepare').mockImplementation(((
      sql: string,
    ) => {
      if (/from "alert_settings"/i.test(sql)) throw new Error('D1 is down')
      return prepare(sql)
    }) as never)
    try {
      await expect(
        deliverAlerts(db, KEYS, [touchdown('g1~play:1')], () =>
          Promise.resolve(true),
        ),
      ).rejects.toThrow('D1 is down')
    } finally {
      spy.mockRestore()
    }
    expect(sent).toEqual([])
  })
})
