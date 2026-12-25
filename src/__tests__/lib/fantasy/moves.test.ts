import { describe, expect, it } from 'vitest'
import type { WireLeague } from '@/lib/fantasy/matchup'
import type { FantasyMove, LandsOn, MoveKind } from '@/lib/fantasy/moves'
import type { FantasySport } from '@/lib/fantasy/sports'
import {
  NOT_FOUND_MS,
  STUCK_MS,
  budgetOf,
  checkMove,
  espnReason,
  landingChangedText,
  moveBody,
  movePeriods,
  readMoveReply,
  rosteredBy,
  settleMove,
  takesEffect,
} from '@/lib/fantasy/moves'

const murray = { espnId: 11, name: 'Keegan Murray' }
const clarkson = { espnId: 22, name: 'Jordan Clarkson' }

describe('moveBody', () => {
  it('sends a claim as a waiver move with its bid, the drop beside it', () => {
    expect(
      moveBody({
        kind: 'claim',
        teamId: 3,
        memberId: '{ABCD}',
        scoringPeriod: 40,
        add: 11,
        drop: 22,
        bid: 7,
      }),
    ).toEqual({
      isLeagueManager: false,
      teamId: 3,
      type: 'WAIVER',
      memberId: '{ABCD}',
      scoringPeriodId: 40,
      executionType: 'EXECUTE',
      bidAmount: 7,
      items: [
        { playerId: 11, type: 'ADD', toTeamId: 3 },
        { playerId: 22, type: 'DROP', fromTeamId: 3 },
      ],
    })
  })

  it('sends an add as a free-agent move and a drop alone as a roster one, neither with a bid', () => {
    const base = {
      teamId: 3,
      memberId: '{ABCD}',
      scoringPeriod: 40,
      drop: 22,
      bid: 5,
    }
    const add = moveBody({ ...base, kind: 'add', add: 11 })
    expect(add.type).toBe('FREEAGENT')
    expect(add).not.toHaveProperty('bidAmount')
    const drop = moveBody({ ...base, kind: 'drop', add: null })
    expect(drop.type).toBe('ROSTER')
    expect(drop).not.toHaveProperty('bidAmount')
    expect(drop.items).toEqual([{ playerId: 22, type: 'DROP', fromTeamId: 3 }])
  })
})

describe('readMoveReply', () => {
  it('reads a made add as done and a taken claim as pending', () => {
    expect(readMoveReply('add', 200, { status: 'EXECUTED' }).status).toBe(
      'done',
    )
    expect(readMoveReply('claim', 200, {}).status).toBe('pending')
  })

  it('reads a refusal with ESPN’s reason', () => {
    expect(
      readMoveReply('add', 409, {
        details: [{ message: 'Roster is full.', type: 'ROSTER_LIMIT' }],
      }),
    ).toEqual({ status: 'refused', reason: 'Roster is full.' })
    expect(readMoveReply('add', 400, null).reason).toBe(
      'ESPN refused it (400).',
    )
  })

  it('reads no answer, a timeout or ESPN failing as unknown', () => {
    for (const status of [null, 408, 500, 503])
      expect(readMoveReply('add', status, null).status).toBe('unknown')
  })
})

describe('espnReason', () => {
  it('finds ESPN’s words wherever it puts them', () => {
    expect(espnReason({ messages: ['Player is locked'] })).toBe(
      'Player is locked',
    )
    expect(espnReason({ message: '  ' })).toBeNull()
    expect(espnReason('nope')).toBeNull()
  })
})

const league = {
  teams: [
    { id: 3, roster: { entries: [{ playerId: 22 }] } },
    {
      id: 4,
      roster: { entries: [{ playerPoolEntry: { player: { id: 33 } } }] },
    },
  ],
} as WireLeague

describe('checkMove', () => {
  const rosters = rosteredBy(league)
  const check = (over: Partial<Parameters<typeof checkMove>[0]>) =>
    checkMove({
      kind: 'add',
      add: murray,
      drop: clarkson,
      teamId: 3,
      rosters,
      ...over,
    })

  it('lets a move go when the rosters still allow it', () => {
    expect(check({})).toBeNull()
    expect(check({ kind: 'drop', add: null })).toBeNull()
  })

  it('stops a move the rosters have overtaken', () => {
    expect(check({ add: { espnId: 33, name: 'Taken' } })).toBe(
      'Taken is on another team now.',
    )
    expect(check({ add: { espnId: 22, name: 'Mine' } })).toBe(
      'Mine is already on your team.',
    )
    expect(check({ drop: { espnId: 99, name: 'Gone' } })).toBe(
      'Gone isn’t on your team any more.',
    )
    expect(check({ kind: 'drop', add: null, drop: null })).toBe(
      'Pick a player first.',
    )
  })
})

describe('settleMove', () => {
  const now = new Date('2026-10-25T20:00:00Z')
  const ago = (ms: number) => new Date(now.getTime() - ms).toISOString()
  const move = (
    over: Partial<FantasyMove>,
  ): Pick<FantasyMove, 'kind' | 'add' | 'drop' | 'status' | 'updatedAt'> => ({
    kind: 'add',
    add: murray,
    drop: null,
    status: 'unknown',
    updatedAt: ago(60_000),
    ...over,
  })
  const on = (entries: Record<number, number>) =>
    new Map(Object.entries(entries).map(([p, t]) => [Number(p), t]))

  it('finds an unknown add done once the Player is on the team', () => {
    expect(settleMove(move({}), on({ 11: 3 }), 3, now)).toEqual({
      status: 'done',
      reason: null,
    })
  })

  it('finds a drop done once the Player has left the team', () => {
    expect(
      settleMove(
        move({ kind: 'drop', add: null, drop: clarkson }),
        on({}),
        3,
        now,
      )?.status,
    ).toBe('done')
  })

  it('waits on an unknown add, then gives it up', () => {
    expect(settleMove(move({}), on({}), 3, now)).toBeNull()
    expect(
      settleMove(move({ updatedAt: ago(NOT_FOUND_MS + 1) }), on({}), 3, now),
    ).toEqual({ status: 'refused', reason: 'ESPN has no record of it.' })
    expect(
      settleMove(
        move({ updatedAt: ago(NOT_FOUND_MS + 1) }),
        on({ 11: 4 }),
        3,
        now,
      )?.reason,
    ).toBe('Another team got them first.')
  })

  it('follows a claim until it’s won or lost', () => {
    const claim = move({ kind: 'claim', status: 'pending' })
    expect(settleMove(claim, on({}), 3, now)).toBeNull()
    expect(settleMove(claim, on({ 11: 3 }), 3, now)?.status).toBe('done')
    expect(settleMove(claim, on({ 11: 4 }), 3, now)?.status).toBe('lost')
    // No answer for a claim: it may be waiting all the same.
    expect(
      settleMove({ ...claim, status: 'unknown' }, on({}), 3, now)?.status,
    ).toBe('pending')
  })

  it('takes a move stuck sending as unknown', () => {
    expect(settleMove(move({ status: 'sending' }), on({}), 3, now)).toBeNull()
    expect(
      settleMove(
        move({ status: 'sending', updatedAt: ago(STUCK_MS + 1) }),
        on({}),
        3,
        now,
      ),
    ).toEqual({ status: 'unknown', reason: null })
    expect(settleMove(move({ status: 'done' }), on({}), 3, now)).toBeNull()
  })
})

describe('budgetOf', () => {
  it('reads what the team has left to bid in a budget league', () => {
    expect(
      budgetOf(
        {
          settings: {
            acquisitionSettings: {
              isUsingAcquisitionBudget: true,
              acquisitionBudget: 100,
              minimumBid: 1,
            },
          },
          teams: [
            { id: 3, transactionCounter: { acquisitionBudgetSpent: 37 } },
          ],
        },
        3,
      ),
    ).toEqual({ left: 63, total: 100, minimum: 1 })
    expect(budgetOf({ settings: {} }, 3)).toBeNull()
  })
})

describe('movePeriods', () => {
  const at = (latest?: number, transaction?: number): WireLeague => ({
    scoringPeriodId: 40,
    status: {
      latestScoringPeriod: latest,
      transactionScoringPeriod: transaction,
    },
  })

  it('takes ESPN’s word for when a move lands', () => {
    expect(movePeriods(at(67, 67))).toEqual({ current: 67, lands: 67 })
    expect(movePeriods(at(67, 68))).toEqual({ current: 67, lands: 68 })
  })

  it('never lands one before now, or nowhere', () => {
    expect(movePeriods(at(1, 0))).toEqual({ current: 1, lands: 1 })
    expect(movePeriods({ scoringPeriodId: 40 })).toEqual({
      current: 40,
      lands: 40,
    })
  })
})

describe('takesEffect', () => {
  const on = (
    landsOn: LandsOn | null,
    kind: MoveKind = 'add',
    sport: FantasySport = 'basketball',
  ) => takesEffect(sport, { kind, landsOn })

  it('is today, the day in full, or the week', () => {
    const lands = { period: 68, date: '2026-12-26', isNow: false }
    expect(on(lands)).toBe('Takes effect Saturday, December 26')
    expect(on({ ...lands, isNow: true })).toBe('Takes effect today')
    const week = { period: 17, date: null, isNow: false }
    expect(on(week, 'drop', 'football')).toBe('Takes effect Week 17')
  })

  it('never calls a day a week: nothing if it isn’t known, unless today', () => {
    const lands = { period: 68, date: null, isNow: false }
    expect(on(lands)).toBeNull()
    expect(on(lands, 'drop', 'baseball')).toBeNull()
    expect(on({ ...lands, isNow: true })).toBe('Takes effect today')
    expect(landingChangedText('basketball', lands)).toBe(
      'This now takes effect on another day. Confirm again.',
    )
  })

  it('is when waivers run for a claim, and nothing if ESPN didn’t say', () => {
    expect(on(null, 'claim')).toBe(
      'Takes effect when waivers run, if your claim wins',
    )
    expect(on(null)).toBeNull()
  })
})
