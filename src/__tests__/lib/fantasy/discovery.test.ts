import { describe, expect, it } from 'vitest'
import {
  discoverLeagues,
  leagueFromUrl,
  readProfile,
} from '@/lib/fantasy/discovery'

describe('discovering Fantasy leagues', () => {
  it('reads preference entries (league, team, sport by game id)', () => {
    const leagues = discoverLeagues({
      preferences: [
        {
          metaData: {
            entry: {
              entryId: 4,
              entryLocation: 'Team',
              entryNickname: 'Blaze',
              gameId: 1,
              seasonId: 2026,
              groups: [{ groupId: 123456, groupName: 'Sunday Funday' }],
            },
          },
        },
        {
          metaData: {
            entry: {
              entryId: 2,
              gameId: 3,
              seasonId: 2027,
              groups: [{ groupId: 777, groupName: 'Hoops' }],
            },
          },
        },
        { metaData: { team: { id: 8 } } },
      ],
    })
    expect(leagues).toEqual([
      {
        sport: 'football',
        leagueId: '123456',
        season: 2026,
        teamId: 4,
        name: 'Sunday Funday',
        teamName: 'Team Blaze',
      },
      {
        sport: 'basketball',
        leagueId: '777',
        season: 2027,
        teamId: 2,
        name: 'Hoops',
        teamName: null,
      },
    ])
  })

  it('reads flat league rows grouped by sport', () => {
    expect(
      discoverLeagues({
        preferences: {
          fantasyBasketball: [
            { leagueId: '123456', leagueName: 'Dynasty', seasonId: 2025 },
          ],
        },
      }),
    ).toEqual([
      {
        sport: 'basketball',
        leagueId: '123456',
        season: 2025,
        teamId: null,
        name: 'Dynasty',
        teamName: null,
      },
    ])
  })

  /** As ESPN answered in January 2027, with made-up values. */
  const entry = (gameId: number, abbrev: string, groupId: unknown) => ({
    id: `p${gameId}`,
    typeId: 9,
    metaData: {
      entry: {
        entryId: 3,
        gameId,
        abbrev,
        seasonId: 2026,
        groups: [{ groupId, groupName: 'Made Up' }],
      },
      inSeason: true,
    },
  })

  it('tells no profile from a profile with no leagues, and counts what it left', () => {
    expect(readProfile(null)).toEqual({
      leagues: [],
      found: { profile: 'none', listed: 0, known: 0, dropped: {} },
    })
    expect(readProfile({ anon: false, preferences: [] }).found).toEqual({
      profile: 'read',
      listed: 0,
      known: 0,
      dropped: {},
    })
    const { leagues, found } = readProfile({
      preferences: [
        entry(1, 'FFL', 11),
        // By its abbreviation, should ESPN renumber it.
        entry(99, 'FBA', 12),
        entry(4, 'FHL', 13),
        entry(1, 'FFL', null),
        { typeId: 1, metaData: { team: {} } },
      ],
    })
    expect(leagues.map((l) => [l.sport, l.leagueId])).toEqual([
      ['football', '11'],
      ['basketball', '12'],
    ])
    expect(found).toEqual({
      profile: 'read',
      listed: 5,
      known: 2,
      dropped: { game: 1, league: 1, other: 1 },
    })
  })

  it('reads a league’s link, and the invitation ESPN’s app shares', () => {
    for (const [url, sport, leagueId] of [
      [
        'https://fantasy.espn.com/football/league?leagueId=24680&seasonId=2026',
        'football',
        '24680',
      ],
      // Whoever copied it has team 3: nothing to say it's the Viewer's.
      [
        'https://fantasy.espn.com/basketball/team?leagueId=99&teamId=3',
        'basketball',
        '99',
      ],
      [
        'Join my league Made Up! https://fantasy.espn.com/football/league/join?leagueId=457&inviteId=eb7e2288-0000-4c61-9c2c-3e7317cb4512',
        'football',
        '457',
      ],
      [
        'https://www.espn.com/fantasy/baseball/league?leagueid=5',
        'baseball',
        '5',
      ],
    ])
      expect(leagueFromUrl(url)).toEqual({ sport, leagueId })
    expect(leagueFromUrl('https://espn.com')).toBeNull()
  })
})
