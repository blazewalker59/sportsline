import { describe, expect, it } from 'vitest'
import type { EspnStandingsGroup } from '@/lib/sources/espn/standings'
import { fetchStandings, parseStandings } from '@/lib/sources/espn/standings'

type Stats = Record<string, string | number>

const team = (id: string, stats: Stats) => ({
  team: { id, displayName: `Team ${id}`, abbreviation: id.toUpperCase() },
  stats: Object.entries(stats).map(([type, v]) =>
    typeof v === 'number'
      ? { type, value: v, displayValue: String(v) }
      : { type, displayValue: v },
  ),
})
const group = (
  name: string,
  entries: Array<ReturnType<typeof team>>,
): EspnStandingsGroup => ({
  name,
  standings: { seasonDisplayName: '2026-27', entries },
})
const view = (s: ReturnType<typeof parseStandings>, id: string) =>
  s!.views.find((v) => v.id === id)!.tables

describe('a League’s Standings', () => {
  it('orders a conference by seed, with where the playoffs cut off', () => {
    const s = parseStandings('nfl', {
      children: [
        {
          abbreviation: 'AFC',
          children: [
            group('AFC East', [
              team('a', {
                playoffseed: 1,
                total: '13-2',
                clincher: 'z',
                streak: 'W3',
              }),
              team('b', {
                playoffseed: 5,
                total: '11-4',
                clincher: 'e',
                streak: '-',
              }),
            ]),
            group('AFC West', [
              team('c', { playoffseed: 4, total: '8-7' }),
              ...[6, 7, 8].map((n) =>
                team(`d${n}`, { playoffseed: n, total: `${10 - n}-9-1` }),
              ),
              team('e2', { playoffseed: 2, total: '10-5' }),
              team('e3', { playoffseed: 3, total: '9-6' }),
            ]),
          ],
        },
      ],
    })
    const [afc] = view(s, 'conference')
    expect(afc.name).toBe('AFC')
    expect(afc.rows.map((r) => r.key)).toEqual([
      'a',
      'e2',
      'e3',
      'c',
      'b',
      'd6',
      'd7',
      'd8',
    ])
    // The fourth seed won its division with a worse record than the fifth.
    expect(afc.rows.slice(0, 5).map((r) => r.gamesBack)).toEqual([
      '–',
      '3',
      '4',
      '5',
      '2',
    ])
    expect(afc.cuts).toEqual([{ after: 7, label: 'Playoffs' }])
    expect(view(s, 'division').map((t) => t.name)).toEqual([
      'AFC East',
      'AFC West',
    ])
    expect(
      view(s, 'overall')[0]
        .rows.map((r) => r.key)
        .slice(0, 3),
    ).toEqual(['a', 'b', 'e2'])
    const b = s!.teams.find((t) => t.key === 'b')
    expect(b).toMatchObject({
      record: '11–4',
      clinched: 'out',
      streak: null,
      conference: { name: 'AFC', rank: 5 },
      division: { name: 'AFC East', rank: 2 },
      overallRank: 2,
    })
    expect(s!.teams.find((t) => t.key === 'a')).toMatchObject({
      clinched: 'in',
      streak: 'W3',
    })
  })

  it('gives the NHL each division’s top three, then the wild card, by points', () => {
    const division = (name: string, from: number) =>
      group(
        `${name} Division`,
        [0, 1, 2, 3, 4].map((i) =>
          team(`${name[0]}${i}`, {
            playoffseed: from + i * 2,
            points: 60 - from - i * 2,
            total: `2${5 - i}-10-5, ${60 - from - i * 2} PTS`,
          }),
        ),
      )
    const s = parseStandings('nhl', {
      children: [
        {
          abbreviation: 'East',
          children: [division('Atlantic', 1), division('Metropolitan', 2)],
        },
      ],
    })
    const tables = view(s, 'conference')
    expect(tables.map((t) => [t.name, t.rows.map((r) => r.key)])).toEqual([
      ['Atlantic', ['A0', 'A1', 'A2']],
      ['Metropolitan', ['M0', 'M1', 'M2']],
      ['East wild card', ['A3', 'M3', 'A4', 'M4']],
    ])
    expect(tables[2].cuts).toEqual([{ after: 2, label: 'Playoffs' }])
    expect(s!.teams.find((t) => t.key === 'M3')).toMatchObject({
      record: '22–10–5',
      points: 52,
      conference: { name: 'East', rank: 8 },
      division: { name: 'Metropolitan', rank: 4 },
      overallRank: 8,
    })
  })

  it('gives a college League its conferences and the AP Top 25', async () => {
    const answers = (rankings: () => unknown) => (url: string) =>
      Promise.resolve().then(
        () =>
          (url.includes('/rankings')
            ? rankings()
            : {
                children: [
                  {
                    shortName: 'Sun Belt',
                    children: [
                      group('Sun Belt - East', [
                        team('1', {
                          playoffseed: 2,
                          total: '9-3',
                          vsconf: '6-2',
                        }),
                      ]),
                      group('Sun Belt - West', [
                        team('2', {
                          playoffseed: 1,
                          total: '8-4',
                          vsconf: '7-1',
                        }),
                      ]),
                    ],
                  },
                ],
              }) as never,
      )
    const s = await fetchStandings(
      'cfb',
      answers(() => ({
        rankings: [
          { type: 'cfp', ranks: [{ current: 1, team: { id: '2' } }] },
          { type: 'ap', ranks: [{ current: 20, team: { id: '1' } }] },
        ],
      })),
    )
    expect(view(s, 'conference')).toEqual([
      {
        name: 'Sun Belt',
        rows: [
          { key: '2', rank: 1, gamesBack: null },
          { key: '1', rank: 2, gamesBack: null },
        ],
        cuts: [],
      },
    ])
    expect(view(s, 'ranking')[0].rows).toEqual([
      { key: '1', rank: 20, gamesBack: null },
    ])
    expect(s!.teams[0]).toMatchObject({
      apRank: 20,
      conferenceRecord: '6–2',
      overallRank: null,
      division: null,
    })

    const without = await fetchStandings(
      'cfb',
      answers(() => {
        throw new Error('down')
      }),
    )
    expect(without!.views.map((v) => v.id)).toEqual(['conference'])
  })

  it('counts a record ESPN gives only in halves', () => {
    const s = parseStandings('nba', {
      children: [
        {
          abbreviation: 'West',
          children: [
            group('Northwest', [
              team('den', { playoffseed: 2, wins: 20, losses: 12 }),
              team('okc', { playoffseed: 1, wins: 24, losses: 9 }),
            ]),
          ],
        },
      ],
    })
    expect(s!.teams[0]).toMatchObject({ record: '20–12', overallRank: 2 })
    expect(view(s, 'conference')[0].rows[1].gamesBack).toBe('3.5')
    // Too few teams for a line to mean anything.
    expect(view(s, 'conference')[0].cuts).toEqual([])
  })

  it('is nothing when ESPN has no teams', () => {
    expect(parseStandings('nba', { children: [] })).toBeNull()
  })
})
