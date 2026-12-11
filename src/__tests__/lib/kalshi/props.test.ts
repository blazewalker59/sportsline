import { describe, expect, it } from 'vitest'
import type { GameBox } from '@/lib/model/types'
import { progressOf, statOf, targetOf } from '@/lib/kalshi/props'

const game = {
  score: { away: 17, home: 6 },
  awayTeam: { id: 'tm_mia', abbreviation: 'MIA', logoUrl: null },
  homeTeam: { id: 'tm_clem', abbreviation: 'CLEM', logoUrl: null },
}
const row = (id: string, values: Array<string>) => ({
  player: { id, name: id },
  note: null,
  sub: false,
  values,
})
const box: GameBox = {
  linescore: {
    segments: [],
    away: [],
    home: [],
    totalColumns: [],
    awayTotals: [],
    homeTotals: [],
  },
  tables: [
    {
      side: 'away',
      title: 'MIA Receiving',
      columns: ['REC', 'YDS', 'AVG', 'TD', 'LONG'],
      rows: [
        row('pl_barkate', ['2', '72', '36.0', '1', '61']),
        row('pl_other', ['5', '140', '28.0', '0', '40']),
      ],
    },
    {
      side: 'home',
      title: 'CLEM Receiving',
      columns: ['REC', 'YDS', 'AVG', 'TD', 'LONG'],
      rows: [row('pl_wesco', ['6', '69', '11.5', '0', '21'])],
    },
  ],
}

describe('stat props', () => {
  it('know which stat a series counts, and skip partial games', () => {
    expect(statOf('cfb', 'KXNCAAFTEAMRECYDS-26OCT03MIACLEM')).toMatchObject({
      table: 'Receiving',
      team: true,
      label: 'rec yds',
    })
    expect(statOf('nfl', 'KXNFLRECYDS-26OCT04INDWAS')?.team).toBe(false)
    expect(statOf('nfl', 'KXNFL1HTOTAL-26OCT04INDWAS')).toBeNull()
    expect(statOf('nfl', 'KXNFLGAME-26OCT04INDWAS')).toBeNull()
    expect(statOf('mlb', 'KXMLBKS-26OCT03NYYTB')?.label).toBe('K')
  })

  it('read the line from the strike, else the title', () => {
    expect(targetOf(299.5, '')).toBe(300)
    expect(targetOf(null, 'Jonathan Taylor: 70+ receiving yards')).toBe(70)
  })

  it("sum a team's column for a team prop", () => {
    expect(
      progressOf({
        league: 'cfb',
        eventTicker: 'KXNCAAFTEAMRECYDS-26OCT03MIACLEM',
        title: 'Miami (FL): 300+ receiving yards',
        floorStrike: 299.5,
        game,
        box,
        teamId: 'tm_mia',
        playerId: null,
      }),
    ).toEqual({ current: 212, target: 300, label: 'rec yds' })
  })

  it("read one player's row for a player prop", () => {
    expect(
      progressOf({
        league: 'cfb',
        eventTicker: 'KXNCAAFRECYDS-26OCT03MIACLEM',
        title: 'Cooper Barkate: 100+ receiving yards',
        floorStrike: 99.5,
        game,
        box,
        teamId: 'tm_mia',
        playerId: 'pl_barkate',
      })?.current,
    ).toBe(72)
  })

  it("show nothing for a player prop whose Player isn't matched", () => {
    expect(
      progressOf({
        league: 'cfb',
        eventTicker: 'KXNCAAFRECYDS-26OCT03MIACLEM',
        title: 'Cooper Barkate: 100+ receiving yards',
        floorStrike: 99.5,
        game,
        box,
        teamId: 'tm_mia',
        playerId: null,
      }),
    ).toBeNull()
  })

  it('show nothing, not 0, for a Player the box score lacks', () => {
    // The wrong namesake (a linebacker on another team) has no row at all.
    const prop = {
      league: 'cfb' as const,
      eventTicker: 'KXNCAAFRECYDS-26OCT03MIACLEM',
      title: 'Cooper Barkate: 100+ receiving yards',
      floorStrike: 99.5,
      game,
      teamId: 'tm_mia',
    }
    expect(progressOf({ ...prop, box, playerId: 'pl_elsewhere' })).toBeNull()
    // One in the box with no row in this stat's table has 0 of it.
    const rushing: GameBox = {
      ...box,
      tables: [
        ...box.tables,
        {
          side: 'away',
          title: 'MIA Rushing',
          columns: ['CAR', 'YDS', 'AVG', 'TD', 'LONG'],
          rows: [row('pl_runner', ['3', '12', '4.0', '0', '6'])],
        },
      ],
    }
    expect(
      progressOf({ ...prop, box: rushing, playerId: 'pl_runner' })?.current,
    ).toBe(0)
  })

  it('use the score for totals', () => {
    expect(
      progressOf({
        league: 'cfb',
        eventTicker: 'KXNCAAFTOTAL-26OCT03MIACLEM',
        title: 'Over 45.5 points scored',
        floorStrike: 45.5,
        game,
        box,
        teamId: null,
        playerId: null,
      }),
    ).toEqual({ current: 23, target: 46, label: 'pts' })
  })
})

describe('more stat props (the markets Viewers hold)', () => {
  const football: GameBox = {
    ...box,
    tables: [
      {
        side: 'away',
        title: 'MIA Passing',
        columns: ['C/ATT', 'YDS', 'AVG', 'TD', 'INT', 'SACKS', 'RTG'],
        rows: [row('pl_qb', ['14/22', '161', '7.3', '1', '1', '1-6', '90.1'])],
      },
      {
        side: 'away',
        title: 'MIA Rushing',
        columns: ['CAR', 'YDS', 'AVG', 'TD', 'LONG'],
        rows: [row('pl_rb', ['12', '58', '4.8', '1', '19'])],
      },
      {
        side: 'away',
        title: 'MIA Receiving',
        columns: ['REC', 'YDS', 'AVG', 'TD', 'LONG', 'TGTS'],
        rows: [row('pl_rb', ['3', '22', '7.3', '1', '12', '4'])],
      },
    ],
  }
  const leg = (eventTicker: string, title: string, playerId: string | null) =>
    progressOf({
      league: 'nfl',
      eventTicker,
      title,
      floorStrike: null,
      game,
      box: football,
      teamId: 'tm_mia',
      playerId,
    })

  it('reads a Protected market as its plain one', () => {
    expect(
      leg(
        'KXNFLPASSYDSPROT-26NOV29BALHOU',
        'C.J. Stroud: 250+ passing yards (Protected)',
        'pl_qb',
      ),
    ).toEqual({ current: 161, target: 250, label: 'pass yds' })
  })

  it('counts an anytime touchdown, rushing and receiving', () => {
    expect(leg('KXNFLTD-26NOV29BALHOU', 'X: 2+ touchdowns', 'pl_rb')).toEqual({
      current: 2,
      target: 2,
      label: 'TD',
    })
    expect(
      leg('KXNFLTDPROT-26NOV29BALHOU', 'X: 1+ touchdowns (Protected)', 'pl_rb')
        ?.current,
    ).toBe(2)
    // The first touchdown isn't a count.
    expect(statOf('nfl', 'KXNFLFIRSTTD-26NOV29BALHOU')).toBeNull()
  })

  it('counts attempts, carries and interceptions', () => {
    expect(
      leg(
        'KXNFLPASSATT-26NOV29SEASF',
        'Mac Jones: 32+ passing attempts',
        'pl_qb',
      ),
    ).toEqual({ current: 22, target: 32, label: 'pass att' })
    expect(
      leg('KXNFLRSHATT-26NOV29SEASF', 'X: 18+ rushing attempts', 'pl_rb')
        ?.current,
    ).toBe(12)
    expect(
      leg('KXNFLPASSINT-26NOV29SEASF', 'X: 1+ passing interceptions', 'pl_qb')
        ?.current,
    ).toBe(1)
  })

  it('follows a spread by the team’s lead', () => {
    // MIA leads 17–6.
    expect(
      leg('KXNFLSPREAD-26NOV29ATLMIN', 'Miami wins by over 2.5 points?', null),
    ).toEqual({ current: 11, target: 3, label: 'pts', margin: true })
    expect(
      progressOf({
        league: 'nfl',
        eventTicker: 'KXNFLSPREAD-26NOV29ATLMIN',
        title: 'Clemson wins by over 2.5 points?',
        floorStrike: 2.5,
        game,
        box: football,
        teamId: 'tm_clem',
        playerId: null,
      }),
    ).toEqual({ current: -11, target: 3, label: 'pts', margin: true })
  })

  it('adds points, rebounds and assists', () => {
    expect(statOf('nba', 'KXNBAPRA-26NOV29LALBOS')?.columns).toEqual([
      'PTS',
      'REB',
      'AST',
    ])
    expect(statOf('nba', 'KXNBAPTSPROT-26NOV29LALBOS')?.label).toBe('pts')
  })
})
