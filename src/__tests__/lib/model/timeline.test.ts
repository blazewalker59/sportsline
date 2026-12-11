import { describe, expect, it } from 'vitest'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/vitest'
import type { Gen } from '@anomaly/tear/pbt'
import type {
  Follow,
  GameSummary,
  TimelineFilter,
  TimelineItem,
} from '@/lib/model/timeline'
import {
  DEFAULT_FOLLOWS,
  coversEvent,
  followsFromParam,
  followsToParam,
  matchesFilter,
} from '@/lib/model/timeline'

function item(overrides: Partial<TimelineItem> = {}): TimelineItem {
  return {
    id: 'i1',
    gameId: 'g1',
    league: 'mlb',
    sportsDay: '2026-10-01',
    kind: 'play',
    side: 'away',
    sequence: 1,
    occurredAt: '2026-10-01T23:00:00Z',
    segmentLabel: 'Top 1st',
    score: { away: 0, home: 0 },
    awayTeam: { id: 'tm_phi', abbreviation: 'PHI', logoUrl: null },
    homeTeam: { id: 'tm_atl', abbreviation: 'ATL', logoUrl: null },
    description: 'Groundout',
    playType: 'field_out',
    significance: 'routine',
    milestone: null,
    status: 'active',
    revisedAt: null,
    overturnOf: null,
    headline: null,
    summary: null,
    players: [{ id: 'pl_judge', name: 'Aaron Judge', role: 'batter' }],
    detail: null,
    ...overrides,
  }
}

describe('matchesFilter', () => {
  it('Team Follow covers every item in that Team’s Games, both sides', () => {
    const follows = [{ kind: 'team' as const, teamId: 'tm_atl' }]
    expect(matchesFilter(item(), { follows })).toBe(true)
    expect(
      matchesFilter(item({ kind: 'milestone', significance: null }), {
        follows,
      }),
    ).toBe(true)
    expect(
      matchesFilter(
        item({
          homeTeam: { id: 'tm_nyy', abbreviation: 'NYY', logoUrl: null },
        }),
        {
          follows,
        },
      ),
    ).toBe(false)
  })

  it('Player Follow covers only Plays naming that player', () => {
    const follows = [{ kind: 'player' as const, playerId: 'pl_judge' }]
    expect(matchesFilter(item(), { follows })).toBe(true)
    expect(matchesFilter(item({ players: [] }), { follows })).toBe(false)
    expect(matchesFilter(item({ kind: 'milestone' }), { follows })).toBe(false)
  })

  it('League Follow hides Routine Plays unless asked', () => {
    const follows = [{ kind: 'league' as const, league: 'mlb' as const }]
    expect(matchesFilter(item(), { follows })).toBe(false)
    expect(matchesFilter(item(), { follows, includeRoutine: true })).toBe(true)
    expect(matchesFilter(item({ significance: 'scoring' }), { follows })).toBe(
      true,
    )
    expect(
      matchesFilter(item({ kind: 'milestone', significance: null }), {
        follows,
      }),
    ).toBe(true)
    expect(
      matchesFilter(item({ league: 'nhl', significance: 'scoring' }), {
        follows,
      }),
    ).toBe(false)
  })

  it('is the union of Follows', () => {
    const follows = [
      { kind: 'league' as const, league: 'nhl' as const },
      { kind: 'player' as const, playerId: 'pl_judge' },
    ]
    expect(matchesFilter(item(), { follows })).toBe(true)
  })
})

// Follows, filters and items from tiny pools: two Games, four Teams, two
// Leagues, two Players, so a filter and an item meet often.
const genPlayers = gen.uniqueArray(gen.constantFrom('pl_a', 'pl_b'), {
  maxLength: 2,
})
const genFollow: Gen<Follow> = gen.oneOf([
  gen
    .constantFrom('mlb', 'nfl')
    .map((league): Follow => ({ kind: 'league', league })),
  gen
    .constantFrom('tm_x', 'tm_y', 'tm_z', 'tm_w')
    .map((teamId): Follow => ({ kind: 'team', teamId })),
  gen
    .constantFrom('pl_a', 'pl_b')
    .map((playerId): Follow => ({ kind: 'player', playerId })),
  gen
    .constantFrom('gm_1', 'gm_2')
    .map((gameId): Follow => ({ kind: 'game', gameId })),
  genPlayers.map((playerIds): Follow => ({ kind: 'fantasy', playerIds })),
])
const genFilter = gen
  .record({
    follows: gen.array(genFollow, { maxLength: 2 }),
    // One Game's filter is the rarer case: most sockets filter by Follows.
    game: gen
      .int({ min: 0, max: 4 })
      .map((n) => (n === 0 ? 'gm_1' : n === 1 ? 'gm_2' : null)),
    includeRoutine: gen.bool(),
  })
  .map(({ follows, game, includeRoutine }): TimelineFilter => ({
    follows,
    includeRoutine,
    ...(game ? { gameId: game } : {}),
  }))
const genItem = gen
  .record({
    gameId: gen.constantFrom('gm_1', 'gm_2'),
    league: gen.constantFrom('mlb' as const, 'nfl' as const),
    away: gen.constantFrom('tm_x', 'tm_y'),
    home: gen.constantFrom('tm_z', 'tm_w'),
    kind: gen.constantFrom('play' as const, 'milestone' as const),
    significance: gen.constantFrom('routine' as const, 'scoring' as const),
    players: genPlayers,
  })
  .map((i) =>
    item({
      gameId: i.gameId,
      league: i.league,
      kind: i.kind,
      significance: i.significance,
      awayTeam: { id: i.away, abbreviation: 'A', logoUrl: null },
      homeTeam: { id: i.home, abbreviation: 'H', logoUrl: null },
      players: i.players.map((id) => ({ id, name: id, role: 'batter' })),
    }),
  )

/** The scoreboard of the Game an item belongs to. */
const gameOf = (i: TimelineItem): GameSummary => ({
  id: i.gameId,
  league: i.league,
  sportsDay: i.sportsDay,
  status: 'live',
  startsAt: '2026-10-01T23:00:00Z',
  awayTeam: { ...i.awayTeam, name: 'Away' },
  homeTeam: { ...i.homeTeam, name: 'Home' },
  score: i.score,
  situation: null,
})

describe('a live socket', () => {
  propTest(
    "that gets a Game's Play also gets that Game's scoreboard",
    property(genFilter, genItem, (filter, i, cx) => {
      const play = coversEvent({ type: 'upsert', item: i }, filter)
      cx.collect(play ? 'gets the play' : 'not its play')
      if (!play) return
      const via = filter.gameId
        ? 'game filter'
        : filter.follows
            .filter((f) => matchesFilter(i, { ...filter, follows: [f] }))
            .map((f) => f.kind)
            .join('+')
      cx.collect(`via ${via}`)
      expect(
        coversEvent({ type: 'game', game: gameOf(i) }, filter),
        'scoreboard follows the play',
      ).toBe(true)
      expect(
        coversEvent({ type: 'remove', id: i.id, gameId: i.gameId }, filter),
        'removal follows the play',
      ).toBe(true)
    }),
  )
})

describe('follows param', () => {
  it('drops anything malformed', () => {
    expect(followsFromParam('league:xfl,team:nope,player:,junk')).toEqual([])
  })

  propTest(
    'round-trips any Follows',
    property(gen.array(genFollow, { maxLength: 4 }), (follows, cx) => {
      cx.collect(`${follows.length} follows`)
      expect(
        followsFromParam(followsToParam(follows)),
        'param round trip',
      ).toEqual(follows)
    }),
  )
})

describe('Game filter', () => {
  it('covers every item in that Game regardless of Follows or Significance', () => {
    expect(matchesFilter(item(), { follows: [], gameId: 'g1' })).toBe(true)
    expect(
      matchesFilter(item({ gameId: 'g2' }), {
        follows: [{ kind: 'league', league: 'mlb' }],
        gameId: 'g1',
      }),
    ).toBe(false)
  })
})

describe('college is opt-in', () => {
  it('leaves the college Leagues out of the default Follows', () => {
    expect(DEFAULT_FOLLOWS).not.toContainEqual({
      kind: 'league',
      league: 'cfb',
    })
    expect(DEFAULT_FOLLOWS).toContainEqual({ kind: 'league', league: 'nfl' })
  })

  it('drops the old Top 25 and Conference forms from the URL', () => {
    expect(followsFromParam('league:nfl,top25:cfb,conference:sec')).toEqual([
      { kind: 'league', league: 'nfl' },
    ])
  })
})
