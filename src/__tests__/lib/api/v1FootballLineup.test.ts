/**
 * A football Lineup over `/api/v1` from end to end: read, changed and
 * followed with only the network replaced, by an ESPN that keeps a roster
 * per week and makes what it's sent. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type * as Vault from '@/lib/kalshi/vault'
import type { WireLineupChange } from '@/lib/fantasy/lineup'
import type { z } from 'zod'
import {
  apiErrorSchema,
  fantasyLineupSchema,
  lineupChangeSchema,
} from '@/lib/api/schemas'

const state = vi.hoisted(() => ({ db: null as unknown, env: {} as unknown }))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
  getDb: () => state.db,
  getCloudflareEnv: () => state.env,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: () => Promise.resolve(),
  isAdmin: () => false,
}))
vi.mock('@/lib/kalshi/vault', async (original) => ({
  ...(await original<typeof Vault>()),
  unseal: (_key: string, sealed: { ciphertext: string }) =>
    Promise.resolve(sealed.ciphertext),
  isLegacy: () => false,
}))

const LEAGUE_ID = 'u1~football~8'
const AT = `/fantasy/${LEAGUE_ID}/lineup`
/** id: name, pro team, eligible slots, injured. */
const PLAYERS: Record<number, [string, number, Array<number>, boolean?]> = {
  1: ['Quinn Back', 1, [0, 7, 20, 21]],
  2: ['Rusty Runner', 1, [2, 3, 23, 7, 20, 21]],
  3: ['Robin Bench', 2, [2, 3, 23, 7, 20, 21]],
  4: ['Wes Wide', 2, [4, 3, 5, 23, 7, 20, 21]],
  5: ['Ty Hurt', 1, [6, 5, 23, 7, 20, 21], true],
  [-16005]: ['Browns D/ST', 5, [16, 20, 21]],
}

describe.skipIf(!isBun)('a football lineup over /api/v1', () => {
  let weeks: Record<number, Record<string, number>>
  let locked: Array<number>
  let scheduleDown: boolean
  let sent: Array<WireLineupChange>
  let scheduleReads: number
  let token: string
  let serve: (request: Request) => Promise<Response>

  /** ESPN: its league, schedule and transactions endpoints. */
  const espn = (input: string | URL | Request, init?: RequestInit) => {
    const url = new URL(input instanceof Request ? input.url : input)
    expect(url.pathname).toContain('/games/ffl/seasons/2026')
    if (url.hostname === 'lm-api-writes.fantasy.espn.com') {
      expect(init?.method).toBe('POST')
      expect(url.pathname).toMatch(/\/leagues\/8\/transactions\/$/)
      const change = JSON.parse(init?.body as string) as WireLineupChange
      sent.push(change)
      for (const i of change.items)
        weeks[change.scoringPeriodId][i.playerId] = i.toLineupSlotId
      return Response.json({ status: 'EXECUTED' })
    }
    expect(url.hostname).toBe('lm-api-reads.fantasy.espn.com')
    if (url.searchParams.get('view') === 'proTeamSchedules_wl') {
      scheduleReads++
      if (scheduleDown) return new Response('', { status: 503 })
      return Response.json({
        settings: {
          proTeams: [
            {
              id: 1,
              abbrev: 'ATL',
              proGamesByScoringPeriod: {
                16: [
                  {
                    date: Date.parse('2026-12-27T18:00:00Z'),
                    homeProTeamId: 1,
                    awayProTeamId: 2,
                  },
                ],
              },
            },
            { id: 2, abbrev: 'BUF' },
          ],
        },
      })
    }
    expect(url.searchParams.get('rosterForTeamId')).toBe('3')
    const week = Number(url.searchParams.get('scoringPeriodId') ?? 16)
    return Response.json({
      scoringPeriodId: week,
      status: {
        latestScoringPeriod: 16,
        transactionScoringPeriod: 16,
        finalScoringPeriod: 17,
      },
      settings: {
        rosterSettings: {
          lineupSlotCounts: {
            0: 1,
            2: 1,
            4: 1,
            6: 1,
            16: 1,
            23: 1,
            20: 2,
            21: 1,
          },
          lineupLocktimeType: 'INDIVIDUAL_GAME',
        },
      },
      teams: [
        { id: 4, owners: ['{OTHER}'] },
        {
          id: 3,
          owners: ['{ABCD}'],
          roster: {
            entries: Object.entries(weeks[week]).map(([id, slot]) => {
              const [fullName, proTeamId, eligibleSlots, injured = false] =
                PLAYERS[Number(id)]
              return {
                playerId: Number(id),
                lineupSlotId: slot,
                playerPoolEntry: {
                  lineupLocked: week === 16 && locked.includes(Number(id)),
                  player: {
                    id: Number(id),
                    fullName,
                    proTeamId,
                    eligibleSlots,
                    injured,
                    stats: [
                      {
                        scoringPeriodId: week,
                        statSourceId: 1,
                        statSplitTypeId: 1,
                        appliedTotal: 12.344,
                      },
                    ],
                  },
                },
              }
            }),
          },
        },
      ],
    })
  }

  const call = (method: string, path: string, body?: unknown) =>
    serve(
      new Request(`https://sportsline.dev/api/v1${path}`, {
        method,
        headers: {
          authorization: `Bearer ${token}`,
          'content-type': 'application/json',
          ...(body ? { 'idempotency-key': crypto.randomUUID() } : {}),
        },
        body: body ? JSON.stringify(body) : undefined,
      }),
    )
  const read = async (week?: number) => {
    const res = await call('GET', week ? `${AT}?period=${week}` : AT)
    expect(res.status).toBe(200)
    return fantasyLineupSchema.parse(await res.json())
  }
  type Lineup = z.output<typeof fantasyLineupSchema>
  const change = (
    from: Lineup,
    moves: Array<{ espnId: number; toSlotId: number }>,
  ) => ({
    changeId: crypto.randomUUID(),
    period: from.period.period,
    revision: from.revision,
    landsOn: from.period.period,
    moves,
  })
  const who = (l: Lineup) =>
    l.rows.map((r) => `${r.slot} ${r.player?.name ?? '–'}`)

  beforeEach(async () => {
    vi.resetModules()
    const week = { 1: 0, 2: 2, 3: 20, 4: 4, 5: 21, [-16005]: 16 }
    weeks = { 16: { ...week }, 17: { ...week } }
    locked = []
    scheduleDown = false
    scheduleReads = 0
    sent = []
    vi.stubGlobal('fetch', (input: string, init?: RequestInit) =>
      Promise.resolve(espn(input, init)),
    )
    const { sqlite, db } = await sqliteDb()
    state.db = db
    const env = { DB: {}, ESPN_ENCRYPTION_KEY: 'k' } as Db.CloudflareEnv
    state.env = env
    for (const sql of [
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0)",
      "INSERT INTO espn_accounts (viewer_id,swid_ciphertext,swid_iv,s2_ciphertext,s2_iv,status,connected_at,moves_enabled) VALUES ('u1','ABCD','i','s2','i','ok','2026-10-01T00:00:00Z',1)",
      `INSERT INTO fantasy_leagues (id,viewer_id,sport,league_id,season,team_id,name,updated_at) VALUES ('${LEAGUE_ID}','u1','football','8',2026,3,'Office','x')`,
    ])
      sqlite.run(sql)
    const { createToken } = await import('@/lib/agents/tokens')
    token = (
      await createToken(
        db as never,
        'u1',
        'iPhone',
        ['read'],
        new Date(),
        'device',
      )
    ).token
    sqlite.run(`UPDATE api_tokens SET scopes = '["read","account","roster"]'`)
    const { serveApiV1 } = await import('@/lib/api/v1')
    serve = (request) => serveApiV1(request, env)
  })

  it('reads a week, swaps two Players, and follows the change', async () => {
    const before = await read()
    expect(before).toMatchObject({
      period: { period: 16, date: null },
      periods: { unit: 'week', last: { period: 17, date: null } },
      editable: true,
    })
    expect(who(before)).toEqual([
      'QB Quinn Back',
      'RB Rusty Runner',
      'WR Wes Wide',
      'TE –',
      'FLEX –',
      'D/ST Browns D/ST',
      'Bench Robin Bench',
      'Bench –',
      'IR Ty Hurt',
    ])
    expect(before.rows[1].player).toMatchObject({
      projected: 12.34,
      lock: { locked: false, at: '2026-12-27T18:00:00.000Z' },
      games: [{ opponent: 'BUF', home: true }],
      moves: [23, 20].map((slotId) => ({
        slotId,
        landsOn: { period: 16, date: null, isNow: true },
      })),
    })

    const body = change(before, [
      { espnId: 2, toSlotId: 20 },
      { espnId: 3, toSlotId: 2 },
    ])
    const made = lineupChangeSchema.parse(
      await (await call('POST', AT, body)).json(),
    )
    expect(made).toMatchObject({
      status: 'done',
      landsOn: { period: 16, date: null, isNow: true },
      moves: [
        { from: 'RB', to: 'Bench' },
        { from: 'Bench', to: 'RB' },
      ],
    })
    expect(sent).toEqual([
      {
        isLeagueManager: false,
        teamId: 3,
        type: 'ROSTER',
        memberId: '{ABCD}',
        scoringPeriodId: 16,
        executionType: 'EXECUTE',
        items: [
          {
            playerId: 2,
            type: 'LINEUP',
            fromLineupSlotId: 2,
            toLineupSlotId: 20,
          },
          {
            playerId: 3,
            type: 'LINEUP',
            fromLineupSlotId: 20,
            toLineupSlotId: 2,
          },
        ],
      },
    ])
    const followed = await call('GET', `${AT}/changes/${body.changeId}`)
    expect(await followed.json()).toEqual(made)
    const after = await read()
    expect(who(after)[1]).toBe('RB Robin Bench')
    expect(after.revision).not.toBe(before.revision)
  })

  it('takes a Player off IR this week, and sets next week ahead', async () => {
    const now = await read()
    expect(
      now.rows.at(-1)?.player?.moves.every((m) => m.landsOn.period === 16),
    ).toBe(true)
    await call('POST', AT, change(now, [{ espnId: 5, toSlotId: 6 }]))
    await call(
      'POST',
      AT,
      change(await read(17), [{ espnId: 3, toSlotId: 23 }]),
    )
    expect(sent.map((s) => [s.type, s.scoringPeriodId])).toEqual([
      ['ROSTER', 16],
      ['FUTURE_ROSTER', 17],
    ])
    expect(who(await read())[3]).toBe('TE Ty Hurt')
    expect(who(await read(17))[4]).toBe('FLEX Robin Bench')
  })

  it('locks only who ESPN has locked, and moves the rest', async () => {
    const before = await read()
    locked = [2]
    const shown = await read()
    expect(shown.rows[1].player).toMatchObject({
      lock: { locked: true, reason: 'game_started' },
      moves: [],
    })
    const refused = await call(
      'POST',
      AT,
      change(before, [
        { espnId: 2, toSlotId: 20 },
        { espnId: 3, toSlotId: 2 },
      ]),
    )
    expect(refused.status).toBe(409)
    expect(apiErrorSchema.parse(await refused.json()).error.code).toBe(
      'player_locked',
    )
    expect(sent).toEqual([])
    await call('POST', AT, change(shown, [{ espnId: 3, toSlotId: 23 }]))
    expect(sent).toHaveLength(1)
  })

  it('isn’t held up when the schedule is down', async () => {
    scheduleDown = true
    const started = Date.now()
    const shown = await read()
    expect(shown.rows[0].player?.games).toBeNull()
    const made = await call(
      'POST',
      AT,
      change(shown, [{ espnId: 3, toSlotId: 23 }]),
    )
    expect(lineupChangeSchema.parse(await made.json()).status).toBe('done')
    expect(Date.now() - started).toBeLessThan(900)
    expect(scheduleReads).toBe(1)
  })
})
