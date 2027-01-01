/**
 * Last night against the real migrations on Bun's in-memory SQLite: which
 * night a thing belongs to, what each Matchup began and ended at, and the
 * card put away. Bun only.
 */

import { eq } from 'drizzle-orm'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { asWritten } from '../../helpers/asWritten'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { MatchupView } from '@/lib/fantasy/matchup'
import type { ViewerContext } from '@/lib/viewer/context'
import { lastNightSchema } from '@/lib/api/schemasExtras'
import {
  fantasyLeagues,
  games,
  kalshiAccounts,
  kalshiMarkets,
  predictionLegs,
  predictions,
  teams,
  timelineItems,
  user,
} from '@/lib/db/schema'
import { recordNight } from '@/lib/fantasy/night'
import { dismissLastNight, readLastNight } from '@/lib/lastNight/read'

vi.mock('@/lib/ops/errors', () => ({ reportError: () => Promise.resolve() }))

/** An instant by its Eastern wall clock in January (UTC−5). */
const et = (day: number, clock: string) =>
  Date.parse(`2027-01-${String(day).padStart(2, '0')}T${clock}:00-05:00`)
const iso = (t: number) => new Date(t).toISOString()
// The night of the 8th, looked at on the morning of the 9th.
const MORNING = et(9, '08:05')

describe.runIf(isBun)('last night', () => {
  let ctx: Pick<ViewerContext, 'db' | 'viewer'>

  beforeEach(async () => {
    const { db } = await sqliteDb()
    ctx = { db, viewer: { id: 'u1' } } as unknown as typeof ctx
    await db.insert(user).values({
      id: 'u1',
      name: 'V',
      email: 'v@example.com',
      emailVerified: true,
    } as never)
    await db.insert(teams).values(
      ['BOS', 'NYK', 'LAL', 'DEN'].map((id) => ({
        id,
        league: 'nba' as const,
        name: id,
        abbreviation: id,
      })),
    )
    const game = (
      id: string,
      away: string,
      home: string,
      startsAt: number,
      day: string,
      score: [number, number],
      status = 'final',
    ) => ({
      id,
      league: 'nba' as const,
      sportsDay: day,
      startsAt: iso(startsAt),
      status,
      awayTeamId: away,
      homeTeamId: home,
      awayScore: score[0],
      homeScore: score[1],
      updatedAt: iso(startsAt),
    })
    await db
      .insert(games)
      .values([
        game('g1', 'BOS', 'NYK', et(8, '19:30'), '2027-01-08', [5, 7]),
        game('late', 'DEN', 'LAL', et(8, '22:30'), '2027-01-08', [101, 99]),
        game('old', 'DEN', 'BOS', et(7, '19:30'), '2027-01-07', [90, 99]),
        game(
          'next',
          'NYK',
          'BOS',
          et(9, '13:00'),
          '2027-01-09',
          [0, 0],
          'scheduled',
        ),
      ])
    await db.insert(kalshiAccounts).values({
      viewerId: 'u1',
      keyId: 'k',
      keyType: 'rsa',
      keyCiphertext: 'x',
      keyIv: 'x',
      scopes: [],
      status: 'active',
      connectedAt: iso(0),
    } as never)
  })

  const predict = async (
    id: string,
    p: {
      pnl: number | null
      settledAt: number | null
      result?: 'won' | 'lost'
      status?: string
      legs?: Array<{ game: string; team: string; won?: boolean }>
    },
  ) => {
    const legs = p.legs ?? [{ game: 'g1', team: 'NYK' }]
    await ctx.db.insert(predictions).values({
      id: `u1~${id}`,
      viewerId: 'u1',
      marketTicker: `KX-${id}`,
      kind: legs.length > 1 ? 'combo' : 'single',
      side: 'yes',
      title: id,
      contracts: 20,
      cost: 10,
      status: p.status ?? 'settled',
      result: p.result ?? null,
      payout: p.result === 'won' ? 20 : 0,
      pnl: p.pnl,
      openedAt: iso(et(7, '12:00')),
      settledAt: p.settledAt && iso(p.settledAt),
      updatedAt: iso(MORNING),
    } as never)
    for (const [position, l] of legs.entries()) {
      const marketTicker = `KXNBAGAME-${id}-${position}`
      await ctx.db.insert(predictionLegs).values({
        predictionId: `u1~${id}`,
        position,
        marketTicker,
        eventTicker: 'KXNBAGAME-X',
        side: 'yes',
        title: `${l.team} wins`,
        gameId: l.game,
        teamId: l.team,
      })
      await ctx.db.insert(kalshiMarkets).values({
        ticker: marketTicker,
        eventTicker: 'KXNBAGAME-X',
        title: 'x',
        result: (l.won ?? p.result === 'won') ? 'yes' : 'no',
        updatedAt: iso(MORNING),
      })
    }
  }

  it('adds up what the night’s own Predictions came to', async () => {
    // Settled after midnight, and one the next morning.
    await predict('won', {
      pnl: 9.654,
      result: 'won',
      settledAt: et(8, '22:20'),
    })
    await predict('late', {
      pnl: -10.4,
      result: 'lost',
      settledAt: et(9, '01:10'),
      legs: [{ game: 'late', team: 'LAL' }],
    })
    await predict('slow', {
      pnl: 9.6,
      result: 'won',
      settledAt: et(9, '07:30'),
      legs: [{ game: 'late', team: 'DEN' }],
    })
    // Lost on this night's Leg, with one still to play.
    await predict('combo', {
      pnl: -10.35,
      result: 'lost',
      settledAt: et(8, '22:20'),
      legs: [
        { game: 'g1', team: 'BOS' },
        { game: 'next', team: 'NYK' },
        { game: 'old', team: 'BOS', won: true },
      ],
    })
    // Another night's, whenever Kalshi got to it.
    await predict('before', {
      pnl: 500,
      result: 'won',
      settledAt: et(8, '07:00'),
      legs: [{ game: 'old', team: 'BOS' }],
    })
    await predict('sold', {
      pnl: 2,
      status: 'closed',
      settledAt: et(8, '15:00'),
      legs: [{ game: 'next', team: 'NYK' }],
    })
    const n = lastNightSchema.parse(await readLastNight(ctx, MORNING))
    expect(n.sportsDay).toBe('2027-01-08')
    expect(n.eventful).toBe(true)
    const p = n.predictions!
    expect(p.rows.map((r) => [r.id, r.outcome, r.pnl, r.note])).toEqual([
      ['u1~late', 'Lost', -10.4, '$10.00 in'],
      ['u1~combo', 'Lost', -10.35, '$10.00 in · 1 of 3 legs'],
      ['u1~won', 'Won', 9.65, '$10.00 in'],
      ['u1~slow', 'Won', 9.6, '$10.00 in'],
      ['u1~sold', 'Sold', 2, '$10.00 in'],
    ])
    expect(p.total).toBe(0.5)
    expect([p.won, p.lost, p.staked]).toEqual([2, 2, 50])
    expect(n.matchups).toBeNull()
  })

  it('counts a lost Combo’s Legs only once each has its result', async () => {
    await predict('combo', {
      pnl: -10.35,
      result: 'lost',
      settledAt: et(8, '22:20'),
      legs: [
        { game: 'g1', team: 'NYK', won: true },
        { game: 'late', team: 'LAL' },
      ],
    })
    const note = async () =>
      (await readLastNight(ctx, MORNING)).predictions!.rows[0].note
    expect(await note()).toBe('$10.00 in · 1 of 2 legs')
    await asWritten(ctx.db)
    await ctx.db
      .update(kalshiMarkets)
      .set({ result: '' })
      .where(eq(kalshiMarkets.ticker, 'KXNBAGAME-combo-1'))
    expect(await note()).toBe('$10.00 in')
  })

  it('leaves the total out while one sold isn’t priced', async () => {
    await predict('won', { pnl: 9, result: 'won', settledAt: et(8, '22:20') })
    await predict('sold', { pnl: null, status: 'closed', settledAt: null })
    const n = await readLastNight(ctx, MORNING)
    expect(n.predictions!.total).toBeNull()
    expect(n.predictions!.rows.map((r) => r.id)).toEqual(['u1~won'])
  })

  it('finds the play it turned on', async () => {
    await predict('won', {
      pnl: 9.65,
      result: 'won',
      settledAt: et(8, '22:20'),
    })
    await ctx.db.insert(timelineItems).values(
      (
        [
          [5, 4],
          [5, 7],
        ] as const
      ).map(([awayScore, homeScore], n) => ({
        id: `g1:${n}`,
        gameId: 'g1',
        itemKey: String(n),
        league: 'nba' as const,
        sportsDay: '2027-01-08',
        awayTeamId: 'BOS',
        homeTeamId: 'NYK',
        kind: 'play' as const,
        side: n ? ('home' as const) : ('away' as const),
        sequence: n,
        occurredAt: iso(et(8, `21:0${n}`)),
        segmentLabel: 'Q4 1:12',
        awayScore,
        homeScore,
        description: 'Jalen Brunson makes 26-foot three point jumper',
        significance: 'scoring' as const,
        status: 'active' as const,
        players: [],
      })),
    )
    const [m, ...rest] = (await readLastNight(ctx, MORNING)).moments
    expect(rest).toEqual([])
    expect([m.id, m.team, m.when, m.line]).toEqual([
      'g1:1',
      'NYK',
      'Q4 1:12',
      'NYK over BOS +$9.65',
    ])
    expect(m.headline).toMatch(/NYK 7–5$/)
  })

  it('is quiet, and gives the card its time', async () => {
    const n = await readLastNight(ctx, MORNING)
    expect(n.eventful).toBe(false)
    expect(n.predictions).toMatchObject({ total: 0, rows: [] })
    // Noon, before the 1pm Game.
    expect(n.cardUntil).toBe(iso(et(9, '12:00')))
    await ctx.db.update(games).set({ startsAt: iso(et(9, '09:30')) })
    expect((await readLastNight(ctx, MORNING)).cardUntil).toBe(
      iso(et(9, '09:30')),
    )
    // Before 6am it's still the night before's.
    expect((await readLastNight(ctx, et(9, '05:59'))).sportsDay).toBe(
      '2027-01-07',
    )
  })

  describe('Matchups', () => {
    const view = (
      mine: number,
      opponent: number,
      matchupPeriod = 3,
      over: Partial<MatchupView> = {},
    ) =>
      ({
        sport: 'basketball',
        matchupPeriod,
        mine: { name: 'Mine', score: mine },
        opponent: { name: 'Theirs', score: opponent },
        ...over,
      }) as MatchupView
    const read = (v: MatchupView, at: number) =>
      recordNight(ctx.db, 'u1~l1', v, at)
    const night = async (now = MORNING) =>
      (await readLastNight(ctx, now)).matchups

    beforeEach(async () => {
      await ctx.db.insert(fantasyLeagues).values({
        id: 'u1~l1',
        viewerId: 'u1',
        sport: 'basketball',
        leagueId: '1',
        season: 2027,
        name: 'Hardwood Heroes',
        updatedAt: iso(0),
      })
    })

    it('keeps where the night began and ended', async () => {
      await read(view(700, 800), et(8, '06:01'))
      await read(view(900, 850), et(8, '21:00'))
      await read(view(1068.5, 1049.5), et(9, '05:58'))
      // A stat corrected in the morning is the next day's.
      await read(view(1067.5, 1049.5), et(9, '06:02'))
      expect(await night()).toEqual([
        {
          leagueId: 'u1~l1',
          league: 'Hardwood Heroes',
          mine: { name: 'Mine', score: 1068.5 },
          opponent: { name: 'Theirs', score: 1049.5 },
          was: { mine: 700, opponent: 800 },
          moved: true,
          categories: null,
        },
      ])
      expect((await readLastNight(ctx, MORNING)).eventful).toBe(true)
    })

    it('ends a matchup that turned before the day was out', async () => {
      await read(view(700, 800), et(8, '06:01'))
      for (const at of ['23:58', '23:59'])
        await read(view(1000, 990), et(8, at))
      for (let m = 0; m < 360; m += 30)
        await read(view(0, 0, 4), et(9, '00:00') + m * 60_000)
      expect((await night())?.[0]).toMatchObject({
        mine: { score: 1000 },
        was: { mine: 700, opponent: 800 },
      })
    })

    it('leaves out what it can’t know', async () => {
      // First read with a Game already on.
      await read(view(700, 800), et(8, '20:00'))
      await read(view(710, 800), et(9, '05:58'))
      expect((await night())?.[0]).toMatchObject({ was: null, moved: null })
      expect((await readLastNight(ctx, MORNING)).eventful).toBe(false)
      // Not read since before the late Game ended.
      await read(view(710, 800), et(9, '06:01'))
      await read(view(720, 800), et(9, '23:00'))
      expect(await night(et(10, '08:00'))).toEqual([])
    })

    it('doesn’t take next week’s 0–0 for how this one ended', async () => {
      await read(view(0, 0, 2), et(9, '04:00'))
      expect(await night()).toEqual([])
    })

    it('counts categories', async () => {
      const c = (mine: string, leader: 'mine' | 'opponent') => ({
        categories: [{ label: 'AST', mine, opponent: '102', leader }],
      })
      await read(view(4, 5, 3, c('98', 'opponent') as never), et(8, '06:01'))
      await read(view(5, 4, 3, c('104', 'mine') as never), et(9, '05:58'))
      expect((await night())?.[0].categories).toEqual([
        { label: 'AST', mine: '104', opponent: '102', leader: 'mine' },
      ])
    })
  })

  it('puts the card away for that night only', async () => {
    await dismissLastNight(ctx, { sportsDay: '2027-01-08' }, MORNING)
    expect((await readLastNight(ctx, MORNING)).dismissed).toBe(true)
    // An older one, late, doesn't bring it back; a day to come can't be.
    await dismissLastNight(ctx, { sportsDay: '2027-01-02' }, MORNING)
    expect((await readLastNight(ctx, MORNING)).dismissed).toBe(true)
    await dismissLastNight(ctx, { sportsDay: '2027-02-02' }, MORNING)
    expect((await readLastNight(ctx, et(10, '08:00'))).dismissed).toBe(false)
  })
})
