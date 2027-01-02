import { describe, expect, it } from 'vitest'
import type { WireLeague } from '@/lib/fantasy/matchup'
import type { WireProSchedule } from '@/lib/fantasy/proSchedule'
import {
  matchupPeriods,
  rosterAverages,
  scheduleDays,
} from '@/lib/fantasy/matchupSchedule'

const at = (iso: string) => Date.parse(iso)
/** Team 1 plays two on day 76 and a late one on 75; 3 and 4 have no time yet on 78. */
const game = (id: number, date: string, away: number, home: number) => ({
  id,
  date: at(date),
  awayProTeamId: away,
  homeProTeamId: home,
})
const late = game(10, '2027-01-03T03:30:00Z', 1, 2)
const first = game(11, '2027-01-03T18:00:00Z', 2, 1)
const second = game(12, '2027-01-04T00:00:00Z', 2, 1)
const unset = { ...game(13, '2027-01-05T05:00:00Z', 3, 4), startTimeTBD: true }
const wire: WireProSchedule = {
  settings: {
    proTeams: [
      { id: 0, abbrev: 'FA' },
      {
        id: 1,
        abbrev: 'Bos',
        proGamesByScoringPeriod: { '75': [late], '76': [second, first] },
      },
      {
        id: 2,
        abbrev: 'NY',
        proGamesByScoringPeriod: { '75': [late], '76': [first, second] },
      },
      { id: 3, abbrev: 'LAL', proGamesByScoringPeriod: { '78': [unset] } },
      { id: 4, abbrev: 'GS', proGamesByScoringPeriod: { '78': [unset] } },
    ],
  },
}

describe('a Matchup’s days', () => {
  it('are its own and the one it’s on, in order, each once', () => {
    const m = { days: [76, 75, 77], scoringPeriod: 74, matchupPeriod: 11 }
    expect(matchupPeriods(m)).toEqual([74, 75, 76, 77])
    expect(matchupPeriods({ scoringPeriod: 17, matchupPeriod: 16 })).toEqual([
      17,
    ])
  })

  it('have each Game once, soonest first, under the day ESPN counts it', () => {
    const days = scheduleDays('basketball', wire, [75, 76, 77, 78])
    expect(days.map((d) => [d.sportsDay, d.games.map((g) => g.id)])).toEqual([
      // 10:30 PM Eastern on the 2nd.
      ['2027-01-02', ['10']],
      // Both ends of a doubleheader.
      ['2027-01-03', ['11', '12']],
      // Nobody plays: that's known too.
      ['2027-01-04', []],
      ['2027-01-05', ['13']],
    ])
    expect(days[0].games[0]).toEqual({
      id: '10',
      startsAt: '2027-01-03T03:30:00.000Z',
      tbd: false,
      away: 1,
      home: 2,
    })
    expect(days[3].games[0].tbd).toBe(true)
  })

  it('are a week in football, which isn’t one day', () => {
    expect(scheduleDays('football', wire, [76])[0].sportsDay).toBeNull()
  })
})

describe('season averages', () => {
  const league = {
    teams: [
      {
        id: 1,
        roster: {
          entries: [
            {
              playerId: 7,
              playerPoolEntry: {
                player: {
                  id: 7,
                  stats: [
                    // Projected, last season's and last night's aren't it.
                    {
                      seasonId: 2027,
                      statSourceId: 1,
                      statSplitTypeId: 0,
                      averageStats: { '0': 99 },
                    },
                    {
                      seasonId: 2026,
                      statSourceId: 0,
                      statSplitTypeId: 0,
                      averageStats: { '0': 98 },
                    },
                    {
                      seasonId: 2027,
                      statSourceId: 0,
                      statSplitTypeId: 5,
                      stats: { '0': 97 },
                    },
                    {
                      seasonId: 2027,
                      statSourceId: 0,
                      statSplitTypeId: 0,
                      stats: { '0': 900 },
                      averageStats: {
                        '0': 22.456,
                        '13': 8.1,
                        '14': 17.2,
                        '5': 3,
                      },
                    },
                  ],
                },
              },
            },
            { playerId: 8, playerPoolEntry: { player: { id: 8 } } },
          ],
        },
      },
    ],
  } as unknown as WireLeague
  const categories = [
    { statId: 0, label: 'PTS', reverse: false },
    { statId: 19, label: 'FG%', reverse: false },
  ]

  it('are this season’s per game, with what the league’s categories need', () => {
    expect(rosterAverages('basketball', 2027, league, categories)).toEqual({
      '7': { '0': 22.46, '13': 8.1, '14': 17.2 },
    })
  })

  it('are only a basketball category league’s', () => {
    expect(rosterAverages('basketball', 2027, league, null)).toBeNull()
    expect(rosterAverages('baseball', 2027, league, categories)).toBeNull()
  })
})
