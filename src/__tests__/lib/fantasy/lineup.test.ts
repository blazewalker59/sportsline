/**
 * Setting a Lineup (docs/adr/0010, "Lineups"): what the screen offers, and
 * a change checked against ESPN's roster read now, sent once and settled
 * later. ESPN is a stand-in that keeps a roster per day. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type * as FantasyClient from '@/lib/fantasy/client'
import type * as Changes from '@/lib/fantasy/lineupChanges'
import type * as Vault from '@/lib/kalshi/vault'
import type { WireLineupChange } from '@/lib/fantasy/lineup'
import type { WireLeague } from '@/lib/fantasy/matchup'
import { ownTeam } from '@/lib/fantasy/lineup'

type Day = 40 | 41 | 42
const state = vi.hoisted(() => ({
  db: null as unknown,
  /** Who's in which slot, by day. */
  rosters: {} as Record<number, Record<number, number>>,
  locked: {} as Record<number, Array<number>>,
  status: {} as object,
  settings: {} as object,
  owners: ['{ABCD}'],
  reads: [] as Array<number | undefined>,
  posts: [] as Array<unknown>,
  /** What ESPN answers, and whether it makes the change. */
  reply: { status: 200, body: {} } as { status: number | null; body: unknown },
  makes: true,
  /** In place of the schedule: one that's slow, or down. */
  schedule: null as Promise<null> | null,
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/ops/errors', () => ({ reportError: () => Promise.resolve() }))
vi.mock('@/lib/kalshi/vault', async (original) => ({
  ...(await original<typeof Vault>()),
  unseal: (_key: string, sealed: { ciphertext: string }) =>
    Promise.resolve(sealed.ciphertext),
  isLegacy: () => false,
}))

// PG 0, C 4, UTIL 11 ×2, Bench 12 ×2, IR 13.
const PLAYERS: Record<
  number,
  { name: string; pro: number; slots: Array<number>; injured?: true }
> = {
  1: { name: 'Pat Point', pro: 1, slots: [0, 11, 12, 13] },
  2: { name: 'Cy Center', pro: 2, slots: [4, 11, 12, 13] },
  3: { name: 'Uma Util', pro: 1, slots: [0, 11, 12, 13] },
  4: { name: 'Ben Bench', pro: 2, slots: [0, 4, 11, 12, 13] },
  5: { name: 'Ira Hurt', pro: 1, slots: [4, 11, 12, 13], injured: true },
  6: { name: 'Hal Hurt', pro: 2, slots: [4, 11, 12, 13], injured: true },
}
const leagueOn = (day: number): WireLeague =>
  structuredClone({
    scoringPeriodId: day,
    status: {
      latestScoringPeriod: 40,
      transactionScoringPeriod: 40,
      finalScoringPeriod: 167,
      ...state.status,
    },
    settings: {
      rosterSettings: {
        lineupSlotCounts: { 0: 1, 4: 1, 7: 0, 11: 2, 12: 1, 13: 1 },
        lineupLocktimeType: 'INDIVIDUAL_GAME',
        ...state.settings,
      },
    },
    teams: [
      { id: 4, owners: ['{OTHER}'] },
      {
        id: 3,
        owners: state.owners,
        roster: {
          entries: Object.entries(state.rosters[day]).map(([id, slot]) => {
            const p = PLAYERS[Number(id)]
            return {
              lineupSlotId: slot,
              playerId: Number(id),
              playerPoolEntry: {
                lineupLocked: state.locked[day]?.includes(Number(id)) ?? false,
                player: {
                  id: Number(id),
                  fullName: p.name,
                  proTeamId: p.pro,
                  eligibleSlots: p.slots,
                  injured: p.injured ?? false,
                  stats: [
                    { id: '002026', statSourceId: 0, appliedAverage: 9 },
                    { id: '002027', statSourceId: 0, appliedAverage: 31.456 },
                  ],
                },
              },
            }
          }),
        },
      },
    ],
  })

vi.mock('@/lib/fantasy/client', async (original) => ({
  ...(await original<typeof FantasyClient>()),
  leagueLineup: (...args: Array<unknown>) => {
    const day = args[5] as number | undefined
    state.reads.push(day)
    return Promise.resolve(leagueOn(day ?? 40))
  },
  quickSchedule: () =>
    state.schedule ??
    Promise.resolve({
      settings: {
        proTeams: [
          {
            id: 1,
            abbrev: 'ONE',
            proGamesByScoringPeriod: {
              '40': [
                {
                  date: Date.parse('2026-11-28T17:00:00Z'),
                  homeProTeamId: 1,
                  awayProTeamId: 9,
                },
              ],
            },
          },
          { id: 9, abbrev: 'NIN' },
        ],
      },
    }),
  postMove: (...args: Array<unknown>) => {
    const change = args[4] as WireLineupChange
    state.posts.push(change)
    const ir = change.items.some(
      (i) => i.fromLineupSlotId === 13 || i.toLineupSlotId === 13,
    )
    // ESPN's own answer to our first real one (December 25, 2026).
    if (ir && change.type === 'FUTURE_ROSTER')
      return Promise.resolve({
        status: 409,
        body: {
          details: [
            { message: 'BE moves not allowed for future lineup transactions.' },
          ],
        },
      })
    // It lands an IR move itself, by transactionScoringPeriod.
    const day = ir
      ? ((state.status as { transactionScoringPeriod?: number })
          .transactionScoringPeriod ?? change.scoringPeriodId)
      : change.scoringPeriodId
    if (state.makes)
      for (const i of change.items)
        state.rosters[day][i.playerId] = i.toLineupSlotId
    return Promise.resolve(state.reply)
  },
}))

describe('ownTeam', () => {
  it('is only the team ESPN says the Viewer owns', () => {
    state.owners = ['{ABCD}']
    state.rosters = { 40: {} }
    expect(ownTeam(leagueOn(40), 'abcd')?.id).toBe(3)
    expect(ownTeam(leagueOn(40), 'nobody')).toBeNull()
  })
})

describe.skipIf(!isBun)('setting a lineup', () => {
  let lib: typeof Changes
  let db: Db.Database
  let sqlite: {
    run: (sql: string) => void
    query: (sql: string) => { all: () => Array<Record<string, unknown>> }
  }
  const env = { DB: {}, ESPN_ENCRYPTION_KEY: 'k' } as Pick<
    Db.CloudflareEnv,
    'DB' | 'ESPN_ENCRYPTION_KEY'
  >
  const leagueRow = async () => {
    const { fantasyLeagues } = await import('@/lib/db/schema')
    return (await db.select().from(fantasyLeagues).get())!
  }
  let row: Awaited<ReturnType<typeof leagueRow>>
  const uuid = () => crypto.randomUUID()
  const now = () => new Date('2026-11-28T18:00:00Z')
  const read = async (day?: Day, at = now()) =>
    (await lib.readLineup(env, 'u1', row, day, at))!
  const player = (l: Awaited<ReturnType<typeof read>>, id: number) =>
    l.rows.find((r) => r.player?.espnId === id)!.player!
  /** A change made from the Lineup as it's read now. */
  const change = async (
    moves: Record<number, number>,
    over: Partial<Changes.LineupRequest> = {},
  ): Promise<Changes.LineupRequest> => {
    const period = over.period ?? 40
    return {
      changeId: uuid(),
      period,
      revision: (await read(period as Day)).revision,
      landsOn: period,
      moves: Object.entries(moves).map(([id, toSlotId]) => ({
        espnId: Number(id),
        toSlotId,
      })),
      ...over,
    }
  }
  const send = (r: Changes.LineupRequest, at = now()) =>
    lib.changeLineup(env, 'u1', row, r, at)
  const stored = () => sqlite.query('SELECT status FROM lineup_changes').all()

  beforeEach(async () => {
    const day = { 1: 0, 2: 4, 3: 11, 4: 12, 5: 13 }
    Object.assign(state, {
      rosters: {
        39: { ...day },
        40: { ...day },
        41: { ...day },
        42: { ...day },
      },
      locked: {},
      status: {},
      settings: {},
      owners: ['{ABCD}'],
      reads: [],
      posts: [],
      reply: { status: 200, body: {} },
      makes: true,
      schedule: null,
    })
    const made = await sqliteDb()
    db = made.db as unknown as Db.Database
    sqlite = made.sqlite as unknown as typeof sqlite
    state.db = db
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO espn_accounts (viewer_id,swid_ciphertext,swid_iv,s2_ciphertext,s2_iv,status,connected_at,moves_enabled) VALUES ('u1','ABCD','i','s2','i','ok','2026-10-01T00:00:00Z',1)",
    )
    sqlite.run(
      "INSERT INTO fantasy_leagues (id,viewer_id,sport,league_id,season,team_id,name,updated_at) VALUES ('u1~basketball~7','u1','basketball','7',2027,3,'Office','x')",
    )
    lib = await import('@/lib/fantasy/lineupChanges')
    row = await leagueRow()
  })

  describe('reading it', () => {
    it('lists starters, bench and IR in order, with empty places', async () => {
      const l = await read()
      expect(l.rows.map((r) => [r.slot, r.player?.espnId ?? null])).toEqual([
        ['PG', 1],
        ['C', 2],
        ['UTIL', 3],
        ['UTIL', null],
        ['Bench', 4],
        ['IR', 5],
      ])
      expect(l).toMatchObject({
        period: { period: 40, date: '2026-11-28' },
        periods: { unit: 'day', last: { period: 167 } },
        editable: true,
        readOnlyReason: null,
      })
      expect(player(l, 1)).toMatchObject({
        average: 31.46,
        lock: { locked: false, reason: null, at: '2026-11-28T17:00:00.000Z' },
        games: [{ opponent: 'NIN', home: true, tbd: false }],
      })
      expect(player(l, 2).games).toEqual([])
    })

    it('offers each place a Player can go, IR only when hurt', async () => {
      const l = await read()
      expect(player(l, 4).moves.map((m) => m.slotId)).toEqual([0, 4, 11])
      expect(player(l, 5).moves.map((m) => m.slotId)).toEqual([4, 11, 12])
      state.rosters[40][5] = 12
      expect(player(await read(), 5).moves.map((m) => m.slotId)).toEqual([
        4, 11, 13,
      ])
    })

    it('locks by ESPN’s word, whatever the clock says', async () => {
      state.locked = { 40: [2] }
      const l = await read(40, new Date('2026-11-28T18:00:00Z'))
      expect(player(l, 1).lock.locked).toBe(false)
      expect(player(l, 2)).toMatchObject({
        lock: { locked: true, reason: 'game_started' },
        moves: [],
      })
      expect(player(await read(41), 2).lock.locked).toBe(false)
    })

    it('lands IR moves when ESPN does, and the rest on their day', async () => {
      state.status = { transactionScoringPeriod: 41 }
      const today = await read()
      const tomorrow = { period: 41, date: '2026-11-29', isNow: false }
      expect(player(today, 5).moves[0].landsOn).toEqual(tomorrow)
      expect(player(today, 4).moves[0].landsOn).toMatchObject({
        period: 40,
        isNow: true,
      })
      expect(player(await read(41), 5).moves[0].landsOn).toEqual(tomorrow)
      expect(player(await read(42), 5).moves).toEqual([])
    })

    it('is read-only when off, over or locked by ESPN', async () => {
      const past = await read(39 as Day)
      expect(past).toMatchObject({
        editable: false,
        readOnlyReason: 'period_over',
      })
      expect(player(past, 1)).toMatchObject({
        lock: { locked: true, reason: 'period_over' },
        moves: [],
      })
      sqlite.run('UPDATE espn_accounts SET moves_enabled = 0')
      const off = await read()
      expect(off.readOnlyReason).toBe('moves_off')
      expect(player(off, 1).moves).toEqual([])
      state.status = { latestScoringPeriod: 168 }
      expect((await read()).readOnlyReason).not.toBe('moves_off')
    })

    it('never shows a team the Viewer doesn’t own', async () => {
      state.owners = ['{SOMEONE}']
      await expect(read()).rejects.toThrow('Couldn’t find your team')
      expect(await lib.readLineup(env, 'u2', row)).toBeNull()
    })
  })

  describe('changing it', () => {
    it('sends a swap as one change, as ESPN’s site does', async () => {
      const made = await send(await change({ 1: 12, 4: 0 }))
      expect(state.posts).toEqual([
        {
          isLeagueManager: false,
          teamId: 3,
          type: 'ROSTER',
          memberId: '{ABCD}',
          scoringPeriodId: 40,
          executionType: 'EXECUTE',
          items: [
            {
              playerId: 1,
              type: 'LINEUP',
              fromLineupSlotId: 0,
              toLineupSlotId: 12,
            },
            {
              playerId: 4,
              type: 'LINEUP',
              fromLineupSlotId: 12,
              toLineupSlotId: 0,
            },
          ],
        },
      ])
      expect(made).toMatchObject({
        status: 'done',
        landsOn: { period: 40, isNow: true },
        moves: [
          { name: 'Pat Point', from: 'PG', to: 'Bench' },
          { name: 'Ben Bench', from: 'Bench', to: 'PG' },
        ],
      })
    })

    it('never waits for the schedule, which only names the day', async () => {
      const r = await change({ 4: 11 })
      state.schedule = new Promise(() => {})
      const made = await send(r)
      expect(made).toMatchObject({
        status: 'done',
        landsOn: { period: 40, date: null, isNow: true },
      })
      expect(state.posts).toHaveLength(1)
    })

    it('reads, and refuses for a new day, without a schedule', async () => {
      state.schedule = Promise.resolve(null)
      expect((await read()).rows[0].player).toMatchObject({
        games: null,
        lock: { locked: false, at: null },
      })
      const r = await change({ 5: 12 })
      state.status = { transactionScoringPeriod: 41 }
      await expect(send(r)).rejects.toMatchObject({
        message: 'This now takes effect on another day. Confirm again.',
        landsOn: { period: 41, date: null, isNow: false },
      })
    })

    it('sends a later day’s as a future one', async () => {
      const made = await send(await change({ 4: 11 }, { period: 41 }))
      expect(state.posts).toMatchObject([
        { type: 'FUTURE_ROSTER', scoringPeriodId: 41 },
      ])
      expect(made.landsOn).toEqual({
        period: 41,
        date: '2026-11-29',
        isNow: false,
      })
    })

    it('never sends the same change twice', async () => {
      const r = await change({ 4: 11 })
      const [a, b] = await Promise.all([send(r), send(r)])
      const again = await send(r)
      expect(state.posts).toHaveLength(1)
      expect([a.id, b.id, again.id]).toEqual([
        r.changeId,
        r.changeId,
        r.changeId,
      ])
      expect(again.status).toBe('done')
      await expect(
        send({ ...r, moves: [{ espnId: 4, toSlotId: 0 }] }),
      ).rejects.toMatchObject({ status: 422 })
    })

    it('has one on its way at a time in a league', async () => {
      const [a, b] = [await change({ 4: 11 }), await change({ 3: 12 })]
      const done = await Promise.allSettled([send(a), send(b)])
      expect(state.posts).toHaveLength(1)
      expect(done.map((d) => d.status).sort()).toEqual([
        'fulfilled',
        'rejected',
      ])
    })

    it('refuses a Player locked since, today or the day it lands', async () => {
      const r = await change({ 4: 11 })
      state.locked = { 40: [4] }
      await expect(send(r)).rejects.toMatchObject({
        status: 409,
        code: 'player_locked',
        message: 'Ben Bench is locked.',
      })
      expect(state.posts).toEqual([])
      expect(stored()).toEqual([])
    })

    it('refuses when the lineup isn’t the one shown', async () => {
      const r = await change({ 4: 11 })
      state.rosters[40][3] = 12
      await expect(send(r)).rejects.toMatchObject({ code: 'lineup_changed' })
      expect(state.posts).toEqual([])
    })

    it('refuses with the new day when a Game starts before an IR move', async () => {
      delete state.rosters[41][4]
      const r = await change({ 5: 12 })
      state.status = { transactionScoringPeriod: 41 }
      await expect(send(r)).rejects.toMatchObject({
        name: 'LandingChanged',
        landsOn: { period: 41, date: '2026-11-29', isNow: false },
        message: 'This now takes effect Sunday, November 29. Confirm again.',
      })
      expect(state.posts).toEqual([])
      // Confirmed for tomorrow: checked against, and sent for, tomorrow.
      expect((await send({ ...r, landsOn: 41 })).status).toBe('done')
      expect(state.posts).toMatchObject([
        { type: 'ROSTER', scoringPeriodId: 40 },
      ])
      expect(state.rosters[40][5]).toBe(13)
      expect(state.rosters[41][5]).toBe(12)
    })

    describe('an IR move after the day’s first Game', () => {
      beforeEach(() => {
        state.status = { transactionScoringPeriod: 41 }
      })
      const sent = async (moves: Record<number, number>, period: number) => {
        const made = await send(await change(moves, { period, landsOn: 41 }))
        expect(made).toMatchObject({
          status: 'done',
          landsOn: { period: 41, isNow: false },
        })
        // Never a future one, whichever day is on screen.
        expect(state.posts).toMatchObject([
          { type: 'ROSTER', scoringPeriodId: 40, executionType: 'EXECUTE' },
        ])
        return state.rosters[41]
      }

      it.each([40, 41])('goes to the bench, from day %i', async (period) => {
        // A drop after the first Game: there's room from tomorrow.
        delete state.rosters[41][4]
        expect((await sent({ 5: 12 }, period))[5]).toBe(12)
        expect(state.rosters[40][5]).toBe(13)
      })

      it('goes straight to an empty starting place', async () => {
        for (const d of [40, 41]) delete state.rosters[d][2]
        expect((await sent({ 5: 4 }, 41))[5]).toBe(4)
      })

      it.each([
        ['bench', 12],
        ['starting', 11],
      ])('swaps with a hurt %s Player', async (_, slot) => {
        for (const d of [40, 41]) {
          delete state.rosters[d][slot === 12 ? 4 : 3]
          Object.assign(state.rosters[d], { 5: slot, 6: 13 })
        }
        const after = await sent({ 5: 13, 6: slot }, 41)
        expect([after[5], after[6]]).toEqual([13, slot])
      })

      it('puts a hurt Player on IR', async () => {
        for (const d of [40, 41]) state.rosters[d][5] = 11
        expect((await sent({ 5: 13 }, 41))[5]).toBe(13)
      })

      it('isn’t sent with other moves, or for a later day', async () => {
        for (const d of [41, 42]) delete state.rosters[d][3]
        await expect(
          send(await change({ 5: 12, 4: 11 }, { period: 41, landsOn: 41 })),
        ).rejects.toThrow('Make the IR move on its own.')
        await expect(
          send(await change({ 5: 12 }, { period: 42, landsOn: 42 })),
        ).rejects.toThrow('Make IR moves from today’s lineup.')
        expect(state.posts).toEqual([])
      })

      it('is offered a full starting place only to swap with someone hurt', async () => {
        const to = async () =>
          player(await read(41), 5).moves.map((m) => m.slotId)
        expect(await to()).not.toContain(4)
        for (const d of [40, 41]) delete state.rosters[d][2]
        expect(await to()).toContain(4)
        expect(player(await read(42), 5).moves).toEqual([])
      })
    })

    it('refuses with the new day when the day turned over', async () => {
      const r = await change({ 4: 11 })
      state.status = { latestScoringPeriod: 41, transactionScoringPeriod: 41 }
      await expect(send(r)).rejects.toMatchObject({
        name: 'LandingChanged',
        landsOn: { period: 41, isNow: true },
      })
      expect(state.posts).toEqual([])
    })

    it('sends an IR move from where they are that day', async () => {
      state.status = { transactionScoringPeriod: 41 }
      state.rosters[41][4] = 11
      await send(await change({ 5: 12, 4: 13 }, { landsOn: 41 })).catch(
        (e: Error) => expect(e.message).toBe('Ben Bench can’t go to IR.'),
      )
      await send(await change({ 5: 12 }, { landsOn: 41 }))
      expect(state.posts).toMatchObject([
        { items: [{ playerId: 5, fromLineupSlotId: 13, toLineupSlotId: 12 }] },
      ])
    })

    it('refuses what the league doesn’t allow, sending nothing', async () => {
      const says = async (moves: Record<number, number>, message: string) =>
        expect(send(await change(moves))).rejects.toThrow(message)
      await says({ 1: 4 }, 'Pat Point can’t go to C.')
      await says({ 4: 0 }, 'No room at PG.')
      await says({ 3: 12 }, 'No room at Bench.')
      await says({ 4: 12 }, 'Your lineup is already set so.')
      await says({ 1: 13 }, 'Pat Point can’t go to IR.')
      await says({ 99: 11 }, 'isn’t on your team')
      expect(state.posts).toEqual([])
      state.settings = { isBenchUnlimited: true }
      expect((await send(await change({ 3: 12 }))).status).toBe('done')
    })

    it('won’t bring someone off IR onto a full roster', async () => {
      state.settings = {
        isBenchUnlimited: true,
        lineupSlotCounts: { 0: 1, 4: 1, 11: 1, 12: 1, 13: 1 },
      }
      await expect(send(await change({ 5: 12 }))).rejects.toThrow(
        'Your roster is full.',
      )
    })

    it('needs the Viewer’s opt-in and their own team', async () => {
      const r = await change({ 4: 11 })
      state.owners = ['{SOMEONE}']
      await expect(send(r)).rejects.toThrow('Couldn’t find your team')
      state.owners = ['{ABCD}']
      sqlite.run('UPDATE espn_accounts SET moves_enabled = 0')
      await expect(send(r)).rejects.toThrow('Turn on roster moves')
      await expect(lib.changeLineup(env, 'u2', row, r)).rejects.toMatchObject({
        status: 404,
      })
      expect(state.posts).toEqual([])
    })

    it('stops at the most an hour', async () => {
      const r = await change({ 4: 11 })
      await send(r)
      const { lineupChanges } = await import('@/lib/db/schema')
      const { sealer } = await import('@/lib/sealed/keys')
      const s = await sealer(db, 'u1')
      const sent = s.open(
        lineupChanges,
        (await db.select().from(lineupChanges).get())!,
      )
      for (let i = 0; i < 59; i++)
        await db
          .insert(lineupChanges)
          .values(s.row(lineupChanges, { ...sent, id: `x${i}` }))
      await expect(send(await change({ 4: 12 }))).rejects.toThrow('this hour')
      expect(state.posts).toHaveLength(1)
    })

    it('keeps ESPN’s refusal', async () => {
      Object.assign(state, {
        makes: false,
        reply: { status: 409, body: { details: [{ message: 'Locked.' }] } },
      })
      expect(await send(await change({ 4: 11 }))).toMatchObject({
        status: 'refused',
        reason: 'Locked.',
      })
    })
  })

  describe('with no answer from ESPN', () => {
    const status = (id: string, minutes: number) =>
      lib.readLineupChange(
        env,
        'u1',
        row,
        id,
        new Date(now().getTime() + minutes * 60_000),
      )
    const lost = async (makes: boolean) => {
      Object.assign(state, { makes, reply: { status: null, body: null } })
      const made = await send(await change({ 4: 11 }))
      expect(made.status).toBe('unknown')
      return made.id
    }

    it('is done once ESPN’s roster shows it, and not sent again', async () => {
      const id = await lost(true)
      expect((await status(id, 0))?.status).toBe('done')
      expect(state.posts).toHaveLength(1)
    })

    it('is refused if ESPN still doesn’t show it', async () => {
      const id = await lost(false)
      expect((await status(id, 1))?.status).toBe('unknown')
      expect(await status(id, 3)).toMatchObject({
        status: 'refused',
        reason: 'ESPN has no record of it.',
      })
    })

    it('stays unknown if the lineup changed some other way', async () => {
      const id = await lost(false)
      state.rosters[40][4] = 0
      const said = await status(id, 3)
      expect(said).toMatchObject({ status: 'unknown' })
      expect(said?.reason).toContain('changed since')
    })

    it('is settled by reading the lineup it’s in', async () => {
      await lost(true)
      await read()
      expect(stored()).toEqual([{ status: 'done' }])
    })

    it('takes one whose Worker was lost as unknown, and lets another go', async () => {
      const id = await lost(false)
      sqlite.run("UPDATE lineup_changes SET status = 'sending'")
      await expect(send(await change({ 4: 11 }))).rejects.toThrow(
        'still on its way',
      )
      expect((await status(id, 0))?.status).toBe('sending')
      Object.assign(state, { makes: true, reply: { status: 200, body: {} } })
      const later = new Date(now().getTime() + 3 * 60_000)
      expect((await send(await change({ 4: 11 }), later)).status).toBe('done')
    })

    it('isn’t shown to anyone else', async () => {
      const id = await lost(true)
      expect(await lib.readLineupChange(env, 'u2', row, id)).toBeNull()
      expect(await status(uuid(), 0)).toBeNull()
    })
  })
})
