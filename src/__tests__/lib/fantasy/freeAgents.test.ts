import { describe, expect, it } from 'vitest'
import type { AvailablePlayer, WireSeasonStat } from '@/lib/fantasy/freeAgents'
import {
  AVAILABLE_LIMIT,
  readEspnAvailable,
  searchAvailable,
  spanStats,
  teamsOf,
} from '@/lib/fantasy/freeAgents'
import { readSleeperAvailable } from '@/lib/fantasy/sleeper/read'

describe('reading ESPN’s Available players', () => {
  const read = readEspnAvailable(
    [
      {
        id: 1,
        onTeamId: 0,
        status: 'FREEAGENT',
        player: {
          id: 1,
          fullName: 'Keegan Murray',
          proTeamId: 23,
          defaultPositionId: 3,
          injuryStatus: 'ACTIVE',
          ownership: { percentOwned: 64.237, percentChange: 3.14 },
        },
      },
      {
        id: 2,
        status: 'WAIVERS',
        player: { fullName: 'Bub Carrington', injuryStatus: 'DAY_TO_DAY' },
      },
      // Rostered after all: left out.
      { id: 3, onTeamId: 4, status: 'ONTEAM', player: { fullName: 'Taken' } },
    ],
    { sport: 'basketball', season: 2027, categories: null },
  )

  it('lists free agents and waiver Players in ESPN’s order', () => {
    expect(read.order).toBe('owned')
    expect(read.players.map((p) => [p.name, p.waivers])).toEqual([
      ['Keegan Murray', false],
      ['Bub Carrington', true],
    ])
    expect(read.players[0]).toMatchObject({
      espnId: 1,
      positionId: 3,
      proTeamId: 23,
      injury: null,
      owned: 64.2,
      ownedChange: 3.1,
    })
    expect(read.players[1]).toMatchObject({
      injury: 'DAY_TO_DAY',
      owned: null,
    })
  })

  it('has everyone when asked, each rostered Player with their team', () => {
    const teamOf = teamsOf({
      teamId: 4,
      standings: null,
      rosters: {
        at: '',
        teams: [{ teamId: 4, name: 'Dunk Dynasty', abbrev: 'DD', players: [] }],
      },
    })
    const one = (id: number, onTeamId: number, percentOwned: number) => ({
      id,
      onTeamId,
      status: onTeamId ? 'ONTEAM' : 'FREEAGENT',
      player: { id, fullName: `P${id}`, ownership: { percentOwned } },
    })
    const all = readEspnAvailable(
      // 5 was picked up between the two reads: they're rostered.
      [
        one(1, 0, 50),
        one(5, 0, 40),
        one(2, 4, 99),
        one(3, 8, 45),
        one(5, 8, 40),
      ],
      { sport: 'basketball', season: 2027, categories: null },
      teamOf,
    )
    expect(all.players.map((p) => [p.name, p.rosteredBy ?? null])).toEqual([
      ['P2', { teamId: 4, team: 'Dunk Dynasty', mine: true }],
      ['P1', null],
      ['P3', { teamId: 8, team: null, mine: false }],
      ['P5', { teamId: 8, team: null, mine: false }],
    ])
    expect(all.players.some((p) => p.waivers)).toBe(false)
  })

  it('keeps every Available and rostered Player past the limit', () => {
    const all = readEspnAvailable(
      Array.from({ length: AVAILABLE_LIMIT + 90 }, (_, i) => ({
        id: i + 1,
        onTeamId: i < 85 ? 2 : 0,
      })),
      { sport: 'football', season: 2026, categories: null },
      (teamId) => ({ teamId, team: 'T', mine: false }),
    )
    expect(all.players.filter((p) => p.rosteredBy)).toHaveLength(85)
    expect(all.players).toHaveLength(AVAILABLE_LIMIT + 85)
  })

  it('lists at most the limit', () => {
    const many = readEspnAvailable(
      Array.from({ length: AVAILABLE_LIMIT + 5 }, (_, i) => ({ id: i + 1 })),
      { sport: 'football', season: 2026, categories: null },
    )
    expect(many.players).toHaveLength(AVAILABLE_LIMIT)
  })
})

describe('Available players’ stats', () => {
  const line = (
    split: number,
    stats: Record<string, number>,
    over: Partial<WireSeasonStat> = {},
  ): WireSeasonStat => ({
    id: `0${split}2027`,
    seasonId: 2027,
    statSourceId: 0,
    statSplitTypeId: split,
    stats,
    ...over,
  })
  const categories = [
    { statId: 19, label: 'FG%', reverse: false },
    { statId: 0, label: 'PTS', reverse: false },
  ]

  it('keeps basketball’s per-game minutes and category stats', () => {
    const read = readEspnAvailable(
      [
        {
          id: 1,
          player: {
            fullName: 'Keegan Murray',
            stats: [
              line(
                0,
                {},
                {
                  averageStats: { 0: 18.237, 13: 7, 14: 15, 40: 31.2, 99: 1 },
                },
              ),
              line(2, {}, { averageStats: { 0: 21 } }),
              // Last season's, and a projection: neither is what they've done.
              line(0, { 0: 99 }, { seasonId: 2026 }),
              line(0, { 0: 30 }, { statSourceId: 1 }),
            ],
          },
        },
      ],
      { sport: 'basketball', season: 2027, categories },
    )
    expect(read).toMatchObject({
      recentLabel: 'Last 15',
      perGame: true,
      categories,
    })
    expect(read.players[0].stats).toEqual({
      season: {
        stats: { 0: 18.24, 13: 7, 14: 15, 40: 31.2 },
        points: null,
        average: null,
      },
      recent: { stats: { 0: 21 }, points: null, average: null },
    })
  })

  it('keeps baseball’s totals', () => {
    const read = readEspnAvailable(
      [{ id: 1, player: { stats: [line(0, { 0: 100, 1: 27, 5: 6 })] } }],
      {
        sport: 'baseball',
        season: 2027,
        categories: [{ statId: 5, label: 'HR', reverse: false }],
      },
    )
    expect(read.perGame).toBe(false)
    expect(read.players[0].stats?.season?.stats).toEqual({
      0: 100,
      1: 27,
      5: 6,
    })
    expect(read.recentLabel).toBeUndefined()
  })

  it('reads a points league’s Fantasy points and per game', () => {
    expect(
      spanStats(
        'football',
        line(0, {}, { appliedTotal: 84.254, appliedAverage: 12.04 }),
        null,
      ),
    ).toEqual({ stats: null, points: 84.25, average: 12.04 })
    expect(spanStats('football', line(0, {}), null)).toBeNull()
    expect(spanStats('football', undefined, null)).toBeNull()
  })
})

describe('reading Sleeper’s Available players', () => {
  it('lists the projected no roster has, most projected first', () => {
    const read = readSleeperAvailable({
      league: { scoring_settings: { rec: 1 } } as never,
      rosters: [
        { roster_id: 1, players: ['10'], reserve: ['11'] },
        { roster_id: 2, players: ['BUF'] },
      ],
      projections: [
        { player_id: '10', player: { first_name: 'On', last_name: 'Team' } },
        { player_id: '11', player: { first_name: 'On', last_name: 'IR' } },
        {
          player_id: '20',
          stats: { pts_ppr: 8.25, pts_std: 6 },
          player: {
            first_name: 'Rashid',
            last_name: 'Shaheed',
            position: 'WR',
            team: 'NO',
            injury_status: 'Questionable',
          },
        },
        {
          player_id: '21',
          stats: { pts_ppr: 12.5 },
          player: { first_name: 'Chase', last_name: 'Brown', position: 'RB' },
        },
        { player_id: 'BUF', player: { last_name: 'Bills', position: 'DEF' } },
        { player_id: 'NE', player: { last_name: 'Patriots', position: 'DEF' } },
      ],
      season: [{ player_id: '21', stats: { pts_ppr: 61.5, gp: 6 } }],
    })
    expect(read.order).toBe('projected')
    expect(read.players.map((p) => [p.name, p.projected])).toEqual([
      ['Chase Brown', 12.5],
      ['Rashid Shaheed', 8.25],
      ['Patriots D/ST', null],
    ])
    expect(read.players[0].stats).toEqual({
      season: { stats: null, points: 61.5, average: 10.25 },
      recent: null,
    })
    expect(read.players[1].stats?.season).toBeNull()
    expect(read.players[1]).toMatchObject({
      sourcePlayerId: '20',
      positionId: 3,
      injury: 'QUESTIONABLE',
      waivers: false,
    })
  })
})

describe('searchAvailable', () => {
  const p = (
    name: string,
    positionId: number,
    teamAbbrev: string,
  ): AvailablePlayer => ({
    espnId: name.length,
    name,
    positionId,
    proTeamId: null,
    teamAbbrev,
    injury: null,
    owned: null,
    ownedChange: null,
    waivers: false,
    projected: null,
  })
  const players = [
    p('Luka Dončić', 1, 'LAL'),
    p('Jaren Jackson Jr.', 4, 'MEM'),
    p('Shai Gilgeous-Alexander', 1, 'OKC'),
  ]
  const names = (found: Array<AvailablePlayer>) => found.map((f) => f.name)

  it('matches the start of each word, accents and punctuation aside', () => {
    expect(names(searchAvailable(players, 'luka don'))).toEqual(['Luka Dončić'])
    expect(names(searchAvailable(players, 'jr'))).toEqual(['Jaren Jackson Jr.'])
    expect(names(searchAvailable(players, 'gilgeous'))).toEqual([
      'Shai Gilgeous-Alexander',
    ])
    expect(names(searchAvailable(players, 'uka'))).toEqual([])
  })

  it('matches a Team, and narrows to a position', () => {
    expect(names(searchAvailable(players, 'mem'))).toEqual([
      'Jaren Jackson Jr.',
    ])
    expect(names(searchAvailable(players, '', [1]))).toEqual([
      'Luka Dončić',
      'Shai Gilgeous-Alexander',
    ])
    expect(searchAvailable(players, '  ')).toHaveLength(3)
  })
})

describe('a Sleeper league’s rostered Players', () => {
  const entry = (id: string, last: string) => ({
    player_id: id,
    stats: { pts_ppr: Number(id) },
    team: 'KC',
    player: { first_name: 'A', last_name: last, position: 'WR', team: 'KC' },
  })
  const input = {
    league: { league_id: 'L', name: 'L', scoring_settings: { rec: 1 } },
    rosters: [
      { roster_id: 1, players: ['10', '11', '0'], reserve: ['11'] },
      { roster_id: 2, players: ['12'], taxi: ['13'] },
      { roster_id: 3, players: null },
    ],
    projections: [entry('10', 'Starter'), entry('20', 'Free')],
    // On reserve: only the season's feed has him.
    season: [entry('11', 'Hurt')],
  } as unknown as Parameters<typeof readSleeperAvailable>[0]
  const teamOf = (teamId: number) => ({
    teamId,
    team: `T${teamId}`,
    mine: teamId === 1,
  })

  it('are left out unless asked for', () => {
    expect(readSleeperAvailable(input).players.map((p) => p.name)).toEqual([
      'A Free',
    ])
  })

  it('include reserve and taxi squads, named by whichever feed has them', () => {
    const all = readSleeperAvailable({
      ...input,
      teamOf,
      names: new Map([['12', 'Kept Name']]),
    })
    expect(
      Object.fromEntries(
        all.players.map((p) => [p.name, p.rosteredBy?.team ?? null]),
      ),
    ).toEqual({
      'A Starter': 'T1',
      'A Free': null,
      'A Hurt': 'T1',
      'Kept Name': 'T2',
      '#13': 'T2',
    })
  })
})
