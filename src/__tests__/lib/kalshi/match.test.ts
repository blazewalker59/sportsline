import { describe, expect, it } from 'vitest'
import {
  findGame,
  kalshiTeamKey,
  leagueOf,
  normalizePlayerName,
  pickPlayer,
  teamMatches,
  teamOfCode,
  tickerTeamCode,
} from '@/lib/kalshi/match'

describe('matching Kalshi to our data', () => {
  it('maps Kalshi league names to ours', () => {
    expect(leagueOf('NFL')).toBe('nfl')
    expect(leagueOf('NCAAFB')).toBe('cfb')
    expect(leagueOf('CFL')).toBeNull()
  })

  it('matches teams on location or nickname, not abbreviation', () => {
    const was = kalshiTeamKey('Washington', 'WAS Commanders')
    expect(teamMatches(was, 'Washington Commanders')).toBe(true)
    expect(teamMatches(was, 'Washington Nationals')).toBe(true)
    expect(
      teamMatches(kalshiTeamKey('Memphis', 'MEM Tigers'), 'Memphis Tigers'),
    ).toBe(true)
    expect(teamMatches(was, 'Indianapolis Colts')).toBe(false)
    // A location Kalshi abbreviates, and a nickname too short to stand alone.
    const cws = kalshiTeamKey('Chicago WS', 'White Sox')
    expect(teamMatches(cws, 'Chicago White Sox')).toBe(true)
    expect(teamMatches(cws, 'Boston Red Sox')).toBe(false)
    expect(teamMatches(cws, 'Chicago Cubs')).toBe(false)
    // Parentheticals and abbreviated schools.
    expect(
      teamMatches(
        kalshiTeamKey('Miami (FL)', 'Miami (FL) Hurricanes'),
        'Miami Hurricanes',
      ),
    ).toBe(true)
    expect(
      teamMatches(
        kalshiTeamKey('Arizona St.', 'Arizona State Sun Devils'),
        'Arizona State Sun Devils',
      ),
    ).toBe(true)
    expect(
      teamMatches(
        kalshiTeamKey('Texas A&M', 'Texas A&M Aggies'),
        'Texas A&M Aggies',
      ),
    ).toBe(true)
  })

  it('finds the Game with both teams, nearest the start', () => {
    const games = [
      {
        id: 'g1',
        startsAt: '2026-10-04T17:00:00Z',
        homeName: 'Washington Commanders',
        awayName: 'Indianapolis Colts',
      },
      {
        id: 'g2',
        startsAt: '2026-10-04T17:00:00Z',
        homeName: 'Cleveland Browns',
        awayName: 'Pittsburgh Steelers',
      },
    ]
    expect(
      findGame(games, {
        homeKey: kalshiTeamKey('Washington', 'WAS Commanders'),
        awayKey: kalshiTeamKey('Indianapolis', 'IND Colts'),
        startsAt: '2026-10-04T13:30:00Z',
      }),
    ).toBe('g1')
    expect(
      findGame(games, {
        homeKey: kalshiTeamKey('Dallas', 'DAL Cowboys'),
        awayKey: kalshiTeamKey('Indianapolis', 'IND Colts'),
        startsAt: null,
      }),
    ).toBeNull()
  })

  it('compares player names without suffixes or accents', () => {
    expect(normalizePlayerName('Marvin Harrison Jr.')).toBe('marvin harrison')
    expect(normalizePlayerName('José Ramírez')).toBe('jose ramirez')
  })
})

describe('isReadOnly', () => {
  it('accepts only keys whose every scope reads', async () => {
    const { isReadOnly } = await import('@/lib/kalshi/scopes')
    expect(isReadOnly(['read'])).toBe(true)
    expect(isReadOnly(['read', 'read::portfolio_balance'])).toBe(true)
    expect(isReadOnly(['read', 'write'])).toBe(false)
    expect(isReadOnly(['write::trade'])).toBe(false)
    // No scopes listed: full access.
    expect(isReadOnly([])).toBe(false)
    expect(isReadOnly(undefined)).toBe(false)
  })
})

describe('payoutOf', () => {
  it("uses Kalshi's revenue when it reports one", async () => {
    const { payoutOf } = await import('@/lib/kalshi/sync')
    expect(
      payoutOf({ revenue: 10200, yes_count_fp: '102.00' }, 'yes', 'won'),
    ).toBe(102)
  })

  it('pays a win with no revenue (as seen on Combos) at $1 a contract', async () => {
    const { payoutOf } = await import('@/lib/kalshi/sync')
    expect(
      payoutOf(
        { revenue: 0, yes_count_fp: '102.00', no_count_fp: '0.00' },
        'yes',
        'won',
      ),
    ).toBe(102)
    expect(payoutOf({ revenue: 0, yes_count_fp: '10.00' }, 'yes', 'lost')).toBe(
      0,
    )
  })
})

describe('a settlement in between', () => {
  const held = { revenue: 0, yes_count_fp: '10.00', no_count_fp: '0.00' }
  it('pays its value when Kalshi reports no revenue, as on Combos', async () => {
    const { payoutOf } = await import('@/lib/kalshi/settlement')
    const market = { settlement_value_dollars: '0.7100' }
    expect(payoutOf(held, 'yes', 'void', market)).toBe(7.1)
    expect(payoutOf({ ...held, value: 71 }, 'yes', 'void')).toBe(7.1)
    expect(
      payoutOf({ ...held, value: 0, value_dollars: '0.0081' }, 'yes', 'void'),
    ).toBe(0.081)
    expect(
      payoutOf(
        { revenue: 0, yes_count_fp: '0', no_count_fp: '10' },
        'no',
        'void',
        market,
      ),
    ).toBe(2.9)
    // Kalshi's own total wins, the exact one first.
    expect(payoutOf({ ...held, revenue: 709 }, 'yes', 'void', market)).toBe(
      7.09,
    )
    expect(
      payoutOf(
        { ...held, revenue: 709, revenue_dollars: '7.0999' },
        'yes',
        'void',
        market,
      ),
    ).toBe(7.0999)
    // Worth nothing is an answer; no answer isn't.
    expect(
      payoutOf(held, 'yes', 'void', { settlement_value_dollars: '0.0000' }),
    ).toBe(0)
    expect(payoutOf(held, 'yes', 'void')).toBeNull()
  })

  it('is won or lost when either the settlement or its market says so', async () => {
    const { resultOf } = await import('@/lib/kalshi/settlement')
    expect(resultOf({ market_result: 'yes' }, {}, 'yes')).toBe('won')
    expect(resultOf({ market_result: '' }, { result: 'no' }, 'yes')).toBe(
      'lost',
    )
    expect(resultOf({ market_result: 'scalar' }, { result: 'no' }, 'no')).toBe(
      'won',
    )
    expect(
      resultOf({ market_result: 'scalar' }, { result: 'scalar' }, 'yes'),
    ).toBe('void')
    expect(resultOf({}, {}, 'yes')).toBe('void')
  })
})

describe('telling apart Players who share a name', () => {
  // The NFL has two Justin Jeffersons: the Vikings' WR and the Browns' LB.
  const wr = { id: 'pl_wr', name: 'Justin Jefferson', teamId: 'tm_min' }
  const lb = { id: 'pl_lb', name: 'Justin Jefferson', teamId: 'tm_cle' }
  const name = 'Justin Jefferson'

  it("reads the team code from a player market's ticker", () => {
    const event = 'KXNFLRECYDS-26DEC10MINNE'
    expect(tickerTeamCode(event, `${event}-MINJJEFFERSON18-80`)).toBe('MIN')
    expect(tickerTeamCode(event, `${event}-NEDMAYE10-200`)).toBe('NE')
    const la = 'KXNFLRECYDS-26DEC10LACLA'
    expect(tickerTeamCode(la, `${la}-LACJHERBERT10-200`)).toBe('LAC')
    expect(tickerTeamCode(la, `${la}-LAMSTAFFORD9-200`)).toBe('LA')
    // No subject, or one of neither team.
    expect(tickerTeamCode(event, 'KXNFLTOTAL-26DEC10MINNE')).toBeNull()
    expect(tickerTeamCode(event, `${event}-KCPMAHOMES15-225`)).toBeNull()
  })

  it("maps the code to the Game's team, also when abbreviations differ", () => {
    const game = [
      { id: 'tm_min', abbreviation: 'MIN' },
      { id: 'tm_ne', abbreviation: 'NE' },
    ]
    const event = 'KXNFLRECYDS-26DEC10MINNE'
    expect(teamOfCode('MIN', event, game)).toBe('tm_min')
    expect(teamOfCode('NE', event, game)).toBe('tm_ne')
    // Kalshi's WAS is ESPN's WSH: the other code settles it.
    const was = [
      { id: 'tm_was', abbreviation: 'WSH' },
      { id: 'tm_ind', abbreviation: 'IND' },
    ]
    expect(teamOfCode('WAS', 'KXNFLPASSYDS-26OCT04INDWAS', was)).toBe('tm_was')
    expect(teamOfCode('XYZ', event, game)).toBeNull()
  })

  it("picks the namesake on the Leg's team", () => {
    expect(pickPlayer([lb, wr], name, { team: 'tm_min', game: [] })).toBe(
      'pl_wr',
    )
    expect(pickPlayer([wr, lb], name, { team: 'tm_cle', game: [] })).toBe(
      'pl_lb',
    )
  })

  it("falls back to the Game's two teams", () => {
    expect(
      pickPlayer([lb, wr], name, { team: null, game: ['tm_ne', 'tm_min'] }),
    ).toBe('pl_wr')
    // The Leg's team has neither: the Game still tells.
    expect(
      pickPlayer([lb, wr], name, { team: 'tm_other', game: ['tm_min'] }),
    ).toBe('pl_wr')
  })

  it('gives no Player rather than guess', () => {
    expect(pickPlayer([lb, wr], name, { team: null, game: [] })).toBeNull()
    expect(
      pickPlayer([lb, wr], name, { team: null, game: ['tm_min', 'tm_cle'] }),
    ).toBeNull()
    const twin = { ...wr, id: 'pl_twin' }
    expect(
      pickPlayer([wr, twin], name, { team: 'tm_min', game: [] }),
    ).toBeNull()
  })

  it('takes a name only one Player has, and ignores other names', () => {
    const jr = { id: 'pl_jr', name: 'Kenneth Walker III', teamId: null }
    expect(
      pickPlayer([jr], 'Kenneth Walker', { team: 'tm_kc', game: [] }),
    ).toBe('pl_jr')
    expect(pickPlayer([wr], 'Van Jefferson', { team: null, game: [] })).toBe(
      null,
    )
  })
})
