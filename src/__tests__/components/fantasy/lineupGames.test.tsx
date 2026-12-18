// @vitest-environment happy-dom
/**
 * A Lineup Player's Game is their Team's Game in the Matchup's window,
 * never an older one the Games at hand happen to hold: a Timeline showing
 * a past Sports Day hands the Matchup sheet that day's Games. The case:
 * Week 15 of 2026, Thursday night; New England played Minnesota last
 * Thursday (Week 14) and host Kansas City on Monday night this week.
 */
import { cleanup, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import type { LineupPlayer, MatchupView } from '@/lib/fantasy/matchup'
import type { GameSummary } from '@/lib/model/timeline'
import { lineupGames } from '@/components/fantasy/gameState'
import { LineupRows } from '@/components/fantasy/Lineup'
import { startersInPlay } from '@/components/fantasy/MatchupHero'
import { currentMatchupGames } from '@/lib/fantasy/matchupWindow'

afterEach(cleanup)

/** Thursday 17 December 2026, 8:30pm Eastern: Week 15's Thursday game on. */
const NOW = new Date('2026-12-18T01:30:00Z')

const team = (abbreviation: string) => ({
  id: `tm_${abbreviation.toLowerCase()}`,
  abbreviation,
  logoUrl: null,
})

const game = (
  id: string,
  away: string,
  home: string,
  sportsDay: string,
  startsAt: string,
  status: string,
  score = { away: 0, home: 0 },
  league: GameSummary['league'] = 'nfl',
): GameSummary =>
  ({
    id,
    league,
    sportsDay,
    status,
    startsAt,
    awayTeam: team(away),
    homeTeam: team(home),
    score,
    situation: status === 'live' ? { segmentLabel: 'Q2 3:10' } : null,
  }) as GameSummary

/** Week 14's Thursday night: Minnesota at New England, 10–9 Final. */
const lastWeek = game(
  'gm_min_ne',
  'MIN',
  'NE',
  '2026-12-10',
  '2026-12-11T01:15:00Z',
  'final',
  { away: 10, home: 9 },
)
/** Week 15's Monday night, Kansas City at New England (stored on its UTC date). */
const mondayNight = game(
  'gm_kc_ne',
  'KC',
  'NE',
  '2026-12-22',
  '2026-12-22T01:15:00Z',
  'scheduled',
)
/** Tonight's Thursday game, San Francisco at the Chargers, live. */
const tonight = game(
  'gm_sf_lac',
  'SF',
  'LAC',
  '2026-12-17',
  '2026-12-18T01:15:00Z',
  'live',
  { away: 7, home: 3 },
)
/** Week 15's Sunday, Pittsburgh at Jacksonville, final (seen from Monday). */
const sunday = game(
  'gm_pit_jax',
  'PIT',
  'JAX',
  '2026-12-20',
  '2026-12-20T18:00:00Z',
  'final',
  { away: 17, home: 20 },
)

const player = (
  name: string,
  abbrev: string,
  over: Partial<LineupPlayer> = {},
): LineupPlayer =>
  ({
    espnId: name.length,
    name,
    slot: 'Bench',
    starter: false,
    positionId: 3,
    proTeamId: null,
    points: 0,
    projected: 7.8,
    injury: null,
    playerId: null,
    headshot: null,
    teamId: `tm_${abbrev.toLowerCase()}`,
    teamLogo: null,
    teamAbbrev: abbrev,
    dayLine: null,
    ...over,
  }) as LineupPlayer

const football = { sport: 'football', scoringPeriod: 15 } as const

describe('a football Lineup’s Games this week', () => {
  it('leaves out a Team’s Final from last week', () => {
    const games = lineupGames(football, 15, [lastWeek, tonight], NOW)
    expect(games.map((g) => g.id)).toEqual(['gm_sf_lac'])
  })

  it('keeps this week’s Games: upcoming, live and Final', () => {
    const games = lineupGames(
      football,
      15,
      [lastWeek, mondayNight, tonight],
      NOW,
    )
    expect(games.map((g) => g.id).sort()).toEqual(['gm_kc_ne', 'gm_sf_lac'])
    // Monday of Week 15: Sunday's Final is still this week's.
    const monday = new Date('2026-12-21T20:00:00Z')
    expect(
      lineupGames(football, 15, [sunday, lastWeek], monday).map((g) => g.id),
    ).toEqual(['gm_pit_jax'])
  })

  it('moves on with the week: Tuesday, last week’s Monday night is over', () => {
    const tuesday = new Date('2026-12-22T16:00:00Z')
    expect(lineupGames(football, 16, [mondayNight], tuesday)).toEqual([])
  })

  it('shows nothing in the summary', () => {
    expect(lineupGames(football, null, [tonight], NOW)).toEqual([])
  })

  it('keeps other Leagues’ Games out', () => {
    const nba = game(
      'gm_nba',
      'BOS',
      'NE',
      '2026-12-17',
      '2026-12-18T00:30:00Z',
      'live',
      undefined,
      'nba',
    )
    expect(currentMatchupGames('nfl', [nba, tonight], NOW)).toEqual([tonight])
  })
})

describe('a daily Lineup’s Games (basketball)', () => {
  const basketball = { sport: 'basketball', scoringPeriod: 58 } as const
  const yesterday = game(
    'gm_y',
    'DEN',
    'LAL',
    '2026-12-16',
    '2026-12-17T03:00:00Z',
    'final',
    { away: 110, home: 101 },
    'nba',
  )
  const today = game(
    'gm_t',
    'DEN',
    'PHX',
    '2026-12-17',
    '2026-12-18T02:00:00Z',
    'scheduled',
    undefined,
    'nba',
  )

  it('shows today’s Game today, never yesterday’s Final', () => {
    expect(
      lineupGames(basketball, 58, [yesterday, today], NOW).map((g) => g.id),
    ).toEqual(['gm_t'])
    // With only yesterday's at hand, today shows none.
    expect(lineupGames(basketball, 58, [yesterday], NOW)).toEqual([])
  })

  it('shows yesterday’s Game on yesterday', () => {
    expect(
      lineupGames(basketball, 57, [yesterday, today], NOW).map((g) => g.id),
    ).toEqual(['gm_y'])
  })
})

describe('the Matchup sheet’s rows', () => {
  const doubs = player('Romeo Doubs', 'NE')
  const show = (games: ReadonlyArray<GameSummary>, byes = false) =>
    render(
      <LineupRows
        sport="football"
        mine={[doubs]}
        theirs={[]}
        games={lineupGames(football, 15, games, NOW)}
        byes={byes}
      />,
    )

  it('shows no Game for a Player whose Team played last week, and keeps him muted', () => {
    const { container } = show([lastWeek, tonight])
    expect(screen.queryByText('Final')).toBeNull()
    expect(screen.queryByText('MIN')).toBeNull()
    // Not played this week: the figure reads muted, as every other one does.
    const figure = container.querySelector('button[aria-expanded] span span')
    expect(figure?.className).toContain('text-muted')
  })

  it('shows this week’s Game once it’s read, ahead of last week’s', () => {
    show([lastWeek, mondayNight])
    expect(screen.getByText('KC')).toBeTruthy()
    expect(screen.getByText('vs')).toBeTruthy()
    expect(screen.queryByText('Final')).toBeNull()
  })

  it('reads a bye week when the week is read and the Team has no Game in it', () => {
    show([lastWeek, tonight], true)
    expect(screen.getByText('Bye week')).toBeTruthy()
  })
})

describe('Starters in play', () => {
  const m = {
    sport: 'football',
    mine: {
      lineup: [
        player('Romeo Doubs', 'NE', { starter: true, slot: 'WR' }),
        player('Puka Nacua', 'LAR', { starter: true, slot: 'WR' }),
        player('Brock Purdy', 'SF', { starter: true, slot: 'QB' }),
      ],
    },
  } as unknown as MatchupView

  it('counts only this week’s Games', () => {
    // Last week's Game, still marked live in a stale read, isn't in play.
    const stale = { ...lastWeek, status: 'live' } as GameSummary
    expect(startersInPlay(m, [stale, tonight], null, NOW)).toEqual({
      live: 1,
      toGo: 0,
    })
    expect(startersInPlay(m, [stale, tonight, mondayNight], null, NOW)).toEqual(
      { live: 1, toGo: 1 },
    )
  })
})
