import { describe, expect, it } from 'vitest'
import type { EspnPreviewSummary } from '@/lib/sources/espn/preview'
import {
  fetchPreview,
  findEvent,
  parsePreview,
} from '@/lib/sources/espn/preview'

const team = (id: string, abbreviation: string) =>
  ({ id, abbreviation, displayName: abbreviation }) as never
const event = (gameDate: string, gameResult: string, score: string) => ({
  gameDate,
  gameResult,
  score,
  atVs: '@',
  opponent: { abbreviation: 'SEA' },
})
const summary: EspnPreviewSummary = {
  header: {
    competitions: [
      {
        competitors: [
          {
            homeAway: 'home',
            team: team('8', 'DET'),
            record: [
              { type: 'total', summary: '11-3' },
              { type: 'home', summary: '7-1' },
            ],
          },
          {
            homeAway: 'away',
            team: team('19', 'NYG'),
            record: [
              { type: 'total', summary: '8-5-1' },
              { type: 'road', summary: '3-2-1' },
            ],
          },
        ] as never,
        broadcasts: [
          {
            type: { shortName: 'TV' },
            market: { type: 'National' },
            media: { shortName: 'ESPN' },
          },
          {
            type: { shortName: 'TV' },
            market: { type: 'Home' },
            media: { shortName: 'WXYZ' },
          },
        ],
      },
    ],
  },
  gameInfo: { venue: { fullName: 'Ford Field', address: { city: 'Detroit' } } },
  pickcenter: [
    {
      details: 'DET -6',
      overUnder: 50.5,
      homeTeamOdds: { moneyLine: -300 },
      awayTeamOdds: { moneyLine: 300 },
    },
  ],
  lastFiveGames: [
    {
      team: { id: '19' },
      events: [
        event('2026-12-20T18:00Z', 'W', '21-13'),
        event('2026-12-06T18:00Z', 'L', '38-10'),
      ],
    },
  ],
  seasonseries: [{ type: 'season', summary: 'Series starts 12/28' }],
  leaders: [
    {
      team: { id: '8' },
      leaders: [
        {
          name: 'passingYards',
          displayName: 'Passing Yards',
          leaders: [
            {
              displayValue: '342-489, 3,740 YDS',
              mainStat: { value: '3,740' },
              athlete: { id: '3046779', displayName: 'Jared Goff' },
            },
          ],
        },
      ],
    },
  ],
  injuries: [
    {
      team: { id: '8' },
      injuries: [
        {
          status: 'Questionable',
          athlete: { displayName: 'A', position: { abbreviation: 'WR' } },
        },
        { status: 'Injured Reserve', athlete: { displayName: 'B' } },
      ],
    },
  ],
}

describe('parsePreview', () => {
  it('reads each side of a Game that hasn’t started', () => {
    expect(parsePreview('nfl', summary)).toEqual({
      venue: 'Ford Field, Detroit',
      channels: ['ESPN'],
      line: 'DET −6',
      overUnder: 50.5,
      homeChance: 0.75,
      series: null,
      away: {
        record: '8–5–1',
        venueRecord: '3–2–1',
        form: [
          { result: 'L', text: '@ SEA 38–10' },
          { result: 'W', text: '@ SEA 21–13' },
        ],
        injuries: [],
      },
      home: {
        record: '11–3',
        venueRecord: '7–1',
        form: [],
        injuries: [{ name: 'A', position: 'WR', status: 'Questionable' }],
      },
      leaders: [
        {
          label: 'Passing Yards',
          away: null,
          home: {
            sourceId: '3046779',
            name: 'Jared Goff',
            headshotUrl: null,
            value: '3,740',
          },
        },
      ],
    })
  })

  it('has ESPN’s own projection over the odds', () => {
    const p = parsePreview('nfl', {
      ...summary,
      predictor: {
        homeTeam: { gameProjection: '60' },
        awayTeam: { gameProjection: '40' },
      },
    })
    expect(p?.homeChance).toBeCloseTo(0.6)
  })

  it('stands on the two Teams alone', () => {
    expect(parsePreview('nba', { header: summary.header })).toMatchObject({
      venue: null,
      line: null,
      homeChance: null,
      leaders: [],
    })
    expect(parsePreview('nba', {})).toBeNull()
  })
})

const at = (id: string, date: string, away: string, home: string) => ({
  id,
  date,
  competitions: [
    {
      competitors: [
        { homeAway: 'home', team: { displayName: home } },
        { homeAway: 'away', team: { displayName: away } },
      ],
    },
  ],
})

describe('another Source’s Game on ESPN', () => {
  const board = {
    events: [
      at('1', '2026-07-04T17:00Z', 'Athletics Athletics', 'Texas Rangers'),
      at('2', '2026-07-04T23:00Z', 'Athletics Athletics', 'Texas Rangers'),
      at('3', '2026-07-04T23:00Z', 'Dallas Stars', 'Montreal Canadiens'),
    ],
  } as never

  it('is found by its Teams, and by its start in a doubleheader', () => {
    const find = (awayName: string, homeName: string, startsAt: string) =>
      findEvent(board, { awayName, homeName, startsAt })
    expect(find('Athletics', 'Texas Rangers', '2026-07-04T23:05:00Z')).toBe('2')
    expect(
      find('Dallas Stars', 'Montréal Canadiens', '2026-07-04T23:00:00Z'),
    ).toBe('3')
    expect(
      find('Dallas Stars', 'Ottawa Senators', '2026-07-04T23:00:00Z'),
    ).toBeNull()
  })

  it('is looked up only when its id isn’t ESPN’s', async () => {
    const asked: Array<string> = []
    const get = <T>(url: string) => {
      asked.push(url.split('/v2/sports/')[1])
      return Promise.resolve(
        (url.includes('scoreboard') ? board : summary) as T,
      )
    }
    const game = {
      sourceGameId: '99',
      sportsDay: '2026-07-04',
      startsAt: '2026-07-04T23:00:00Z',
      awayName: 'Dallas Stars',
      homeName: 'Montréal Canadiens',
    }
    await fetchPreview({ ...game, league: 'nba' }, get)
    await fetchPreview({ ...game, league: 'nhl' }, get)
    expect(asked).toEqual([
      'basketball/nba/summary?event=99',
      'hockey/nhl/scoreboard?dates=20260704',
      'hockey/nhl/summary?event=3',
    ])
  })
})
