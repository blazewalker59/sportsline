import { afterEach, describe, expect, it, vi } from 'vitest'
import type { AvailablePlayer } from '@/lib/fantasy/freeAgents'
import type { WireProGame, WireProSchedule } from '@/lib/fantasy/proSchedule'
import { fantasyPlayersSchema } from '@/lib/api/schemas'
import {
  IN_PROGRESS_MS,
  nextGames,
  periodDay,
  upcomingGames,
} from '@/lib/fantasy/proSchedule'
import { attachNextGames } from '@/lib/fantasy/sync'

const NOW = Date.parse('2026-10-31T16:00:00Z')
const HOUR = 60 * 60_000

const wire: WireProSchedule = {
  settings: {
    proTeams: [
      { id: 0, abbrev: 'FA' },
      {
        id: 12,
        abbrev: 'LAC',
        proGamesByScoringPeriod: {
          '1': [
            { date: NOW - 2 * 24 * HOUR, homeProTeamId: 12, awayProTeamId: 13 },
          ],
          '4': [
            { date: NOW + 30 * HOUR, homeProTeamId: 13, awayProTeamId: 12 },
          ],
          '3': [
            {
              date: NOW + 3 * HOUR,
              homeProTeamId: 12,
              awayProTeamId: 13,
              startTimeTBD: true,
            },
          ],
        },
      },
      {
        id: 13,
        abbrev: 'LAL',
        proGamesByScoringPeriod: {
          '2': [
            {
              date: NOW - IN_PROGRESS_MS + 1,
              homeProTeamId: 99,
              awayProTeamId: 13,
            },
          ],
        },
      },
      {
        id: 14,
        abbrev: 'OFF',
        proGamesByScoringPeriod: {
          '1': [
            {
              date: NOW - IN_PROGRESS_MS - 1,
              homeProTeamId: 14,
              awayProTeamId: 12,
            },
          ],
        },
      },
    ],
  },
}

describe('nextGames', () => {
  const next = nextGames(wire, NOW)

  it('finds each Team’s soonest Game from now, whatever its period', () => {
    expect(next.get(12)).toEqual({
      startsAt: NOW + 3 * HOUR,
      opponent: 'LAL',
      home: true,
      tbd: true,
    })
  })

  it('still counts a Game that may be on, and names a road opponent it can', () => {
    expect(next.get(13)).toEqual({
      startsAt: NOW - IN_PROGRESS_MS + 1,
      opponent: null,
      home: false,
      tbd: false,
    })
  })

  it('leaves out free agency and Teams with nothing left', () => {
    expect(next.has(0)).toBe(false)
    expect(next.has(14)).toBe(false)
  })
})

describe('upcomingGames', () => {
  /** Boston's Games, by scoring period, against New York at home. */
  const games = (byPeriod: Record<string, Array<WireProGame>>) =>
    upcomingGames(
      {
        settings: {
          proTeams: [
            { id: 0, abbrev: 'FA' },
            {
              id: 2,
              abbrev: 'BOS',
              proGamesByScoringPeriod: Object.fromEntries(
                Object.entries(byPeriod).map(([p, all]) => [
                  p,
                  all.map((g) => ({
                    homeProTeamId: 2,
                    awayProTeamId: 10,
                    startTimeTBD: false,
                    validForLocking: true,
                    ...g,
                  })),
                ]),
              ),
            },
            { id: 10, abbrev: 'NYY' },
          ],
        },
      },
      NOW,
    )
  const when = (byPeriod: Record<string, Array<WireProGame>>) =>
    games(byPeriod)
      .get(2)!
      .map((g) => [g.period, (g.startsAt - NOW) / HOUR])

  it('is the next four, soonest first, each with its period', () => {
    const all = games({
      '9': [{ date: NOW + 99 * HOUR }],
      '5': [{ date: NOW + 3 * HOUR }],
      '6': [{ date: NOW + 27 * HOUR, homeProTeamId: 10, awayProTeamId: 2 }],
      '7': [{ date: NOW + 51 * HOUR }],
      '8': [{ date: NOW + 75 * HOUR }],
    }).get(2)!
    expect(all.map((g) => g.period)).toEqual([5, 6, 7, 8])
    expect(all[1]).toEqual({
      startsAt: NOW + 27 * HOUR,
      opponent: 'NYY',
      home: false,
      tbd: false,
      period: 6,
    })
  })

  it('leaves out one that has started, which nextGame can still be', () => {
    expect(
      when({ '5': [{ date: NOW - HOUR }], '6': [{ date: NOW + 23 * HOUR }] }),
    ).toEqual([[6, 23]])
    expect(when({ '5': [{ date: NOW }] })).toEqual([])
  })

  it('is two Games in one period for a doubleheader', () => {
    expect(
      when({ '5': [{ date: NOW + 7 * HOUR }, { date: NOW + 2 * HOUR }] }),
    ).toEqual([
      [5, 2],
      [5, 7],
    ])
  })

  it('leaves out a Game put off, and has its makeup', () => {
    expect(
      when({
        '5': [{ id: 1, date: NOW + 3 * HOUR, validForLocking: false }],
        '6': [
          { id: 3, date: NOW + 21 * HOUR },
          { id: 2, date: NOW + 27 * HOUR },
        ],
      }),
    ).toEqual([
      [6, 21],
      [6, 27],
    ])
  })

  it('skips a football bye, and keeps a Game with no time set', () => {
    const tbd = { startTimeTBD: true, validForLocking: false }
    const all = {
      '16': [{ date: NOW + 24 * HOUR }],
      '18': [{ date: NOW + 360 * HOUR, ...tbd }],
    }
    expect(when(all)).toEqual([
      [16, 24],
      [18, 360],
    ])
    expect(games(all).get(2)![1]!.tbd).toBe(true)
  })

  it('is empty for a Team with none left, and has no free agency', () => {
    expect(games({}).get(10)).toEqual([])
    expect(games({}).has(0)).toBe(false)
  })
})

describe('attachNextGames', () => {
  afterEach(() => vi.unstubAllGlobals())
  const men = (...ids: Array<number | null>) =>
    ids.map((proTeamId) => ({ proTeamId })) as unknown as Array<AvailablePlayer>

  it('reads the schedule once however many Players there are', async () => {
    const read = vi.fn(() => Promise.resolve(Response.json(wire)))
    vi.stubGlobal('fetch', read)
    const all = men(...Array.from({ length: 300 }, () => 12), null, 77)
    await attachNextGames({ sport: 'basketball', season: 3001 }, all, NOW)
    expect(read).toHaveBeenCalledTimes(1)
    // As it was: the four fields, and no more.
    expect(all[0]!.nextGame).toEqual({
      startsAt: NOW + 3 * HOUR,
      opponent: 'LAL',
      home: true,
      tbd: true,
    })
    expect(all[299]!.upcoming?.map((g) => g.period)).toEqual([3, 4])
    expect(all[300]).toMatchObject({ nextGame: null, upcoming: null })
    expect(all[301]).toMatchObject({ nextGame: null, upcoming: null })
  })

  it('leaves both unset when it can’t be read', async () => {
    vi.stubGlobal('fetch', () =>
      Promise.resolve(new Response('no', { status: 404 })),
    )
    const all = men(12)
    await attachNextGames({ sport: 'basketball', season: 3002 }, all, NOW)
    expect(all[0]).toEqual({ proTeamId: 12 })
  })

  it('is optional in the contract', () => {
    const row = fantasyPlayersSchema.shape.tables.element.shape.players.element
    expect(row.shape.upcoming.safeParse(undefined).success).toBe(true)
    expect(row.shape.upcoming.safeParse(null).success).toBe(true)
  })
})

describe('periodDay', () => {
  const at = (iso: string) => ({ date: Date.parse(iso) })
  const season: WireProSchedule = {
    settings: {
      proTeams: [
        {
          id: 18,
          proGamesByScoringPeriod: {
            '65': [at('2026-12-24T03:30:00Z')],
            '67': [at('2026-12-25T17:00:00Z')],
          },
        },
      ],
    },
  }

  it('is a Game’s day in Eastern time, counted on over days without one', () => {
    expect(periodDay(season, 67)).toBe('2026-12-25')
    // A late West Coast Game, already the 24th in UTC.
    expect(periodDay(season, 65)).toBe('2026-12-23')
    expect(periodDay(season, 68)).toBe('2026-12-26')
    expect(periodDay(season, 75)).toBe('2027-01-02')
    expect(periodDay({}, 67)).toBeNull()
  })
})
