/** The Outlook put together: lines, conflicts, both sides, and what's old. */

import { describe, expect, it } from 'vitest'
import {
  NOW,
  ago,
  category,
  game,
  hoops,
  input,
  league,
  leg,
  prediction,
  starter,
} from './fixtures'
import type { LegIn } from './fixtures'
import type { OutlookInput } from '@/lib/outlook/outlook'
import { buildOutlook } from '@/lib/outlook/outlook'
import { outlookSchema } from '@/lib/api/schemas'

const G = game('BOS', 'NYK', [88, 91])
const LATE = game('MIN', 'DEN', [19, 24], { startsAt: '2026-12-06T01:00:00Z' })
const BOX = hoops(
  { tatum: [33, 19], brown: [30, 14] },
  { brunson: [32, 25], towns: [30, 18] },
)
const boxes = { [G.id]: BOX }
const pts = (
  player: string,
  strike: number,
  name: string,
  over: Partial<LegIn> = {},
) => leg({ market: 'PTS', game: G, box: BOX, strike, player, name, ...over })
const tatum = (over: Partial<LegIn> = {}) =>
  pts('tatum', 24.5, 'Jayson Tatum', over)
const brunson = (over: Partial<LegIn> = {}) =>
  pts('brunson', 29.5, 'Jalen Brunson', over)
const knicks = () => leg({ market: 'GAME', game: G, team: 'NYK' })

/** Built, and held to the contract exactly. */
function build(over: Parameters<typeof input>[0]) {
  const built = buildOutlook(input({ games: [G], boxes, ...over }))
  expect(outlookSchema.parse(built)).toEqual(built)
  return built
}
const only = (over: Parameters<typeof input>[0]) => build(over).games[0]

describe('the lines', () => {
  it('reads as the mockup does', () => {
    const { games, stakes } = build({
      predictions: [
        prediction('combo', [brunson(), knicks()], { chance: 0.27 }),
        prediction('single', [tatum()]),
      ],
      leagues: [
        league(
          'Hardwood Heroes',
          [
            starter('brunson', 'NYK', { name: 'Jalen Brunson', points: 41 }),
            starter('towns', 'NYK', { points: 35.5 }),
          ],
          [starter('tatum', 'BOS', { name: 'Jayson Tatum', points: 38.5 })],
        ),
      ],
    })
    expect(
      games[0].lines.map((l) => [l.title, l.note, l.figure, l.detail]),
    ).toEqual([
      ['Tatum', 'Prediction and Opp. starter', '6 more', '19 of 25 pts'],
      ['Brunson', 'Combo · Your starter', '5 more', '25 of 30 pts'],
      ['New York win', 'Combo', 'Up 3', null],
    ])
    expect(games[0].lines.map((l) => l.conflict !== null)).toEqual([
      true,
      false,
      false,
    ])
    expect(games[0].matchups).toMatchObject([
      { name: 'Hardwood Heroes', mine: '76.5', opponent: '38.5' },
    ])
    expect(stakes.map((s) => [s.label, s.value])).toEqual([
      ['Combo', '27%'],
      ['Hardwood Heroes', 'Down 13.5'],
      ['Tatum 25+ pts', '41%'],
    ])
  })

  it('puts the same market in two Predictions on one line, two lines apart', () => {
    const { lines, predictions } = only({
      predictions: [
        prediction('a', [brunson(), knicks()]),
        prediction('b', [brunson()]),
        prediction('c', [pts('brunson', 34.5, 'Jalen Brunson')]),
      ],
    })
    expect(lines.map((l) => [l.title, l.note, l.figure])).toEqual([
      ['Brunson', 'Combo · Prediction', '5 more'],
      ['Brunson', 'Prediction', '10 more'],
      ['New York win', 'Combo', 'Up 3'],
    ])
    expect(new Set(lines.map((l) => l.id)).size).toBe(3)
    expect(predictions.map((p) => p.id)).toEqual(['a', 'b', 'c'])
  })

  it('tells two of a name apart', () => {
    const { lines } = only({
      predictions: [
        prediction('a', [
          pts('brown', 24.5, 'Jaylen Brown'),
          pts('towns', 24.5, 'Moses Brown'),
        ]),
      ],
    })
    expect(lines.map((l) => l.title)).toEqual(['J. Brown', 'M. Brown'])
  })

  it('holds its order as counts move', () => {
    const at = (tatumPts: number, brunsonPts: number) => {
      const b = hoops({ tatum: [30, tatumPts] }, { brunson: [30, brunsonPts] })
      return only({
        boxes: { [G.id]: b },
        predictions: [
          prediction('a', [tatum({ box: b }), brunson({ box: b })]),
        ],
      }).lines.map((l) => l.id)
    }
    expect(at(2, 28)).toEqual(at(24, 1))
  })
})

describe('Legs that are over', () => {
  it('a hit one leaves, and the rest of its Combo stays', () => {
    const { lines } = only({
      predictions: [
        prediction('a', [pts('brunson', 24.5, 'Jalen Brunson'), knicks()]),
      ],
    })
    expect(lines.map((l) => l.title)).toEqual(['New York win'])
  })

  it('one settled in between leaves without sinking its Combo', () => {
    const { lines, predictions } = only({
      predictions: [
        prediction('a', [tatum({ over: { settled: 'between' } }), knicks()], {
          maxPayout: 29.2,
        }),
      ],
    })
    expect(lines.map((l) => l.title)).toEqual(['New York win'])
    expect(predictions[0].pays).toBe(29.2)
  })

  it.each([
    ['by Kalshi’s word', tatum({ over: { status: 'lost' } })],
    ['by the count', tatum({ no: true, strike: 18.5 })],
    [
      'in another Game, finished tonight',
      leg({
        market: 'GAME',
        game: game('MIN', 'DEN', [100, 90], { status: 'final' }),
        team: 'DEN',
      }),
    ],
  ])('a Combo with a Leg lost %s needs nothing', (_, lost) => {
    const { games, stakes } = build({
      predictions: [prediction('a', [lost, brunson(), knicks()])],
    })
    expect(games).toEqual([])
    expect(stakes).toEqual([])
  })

  it('ignores a Combo held against, and Predictions no longer open', () => {
    const legs = [brunson(), knicks()]
    expect(
      build({
        predictions: [
          prediction('no', legs, { side: 'no' }),
          prediction('sold', legs, { status: 'closed' }),
          prediction('done', legs, { status: 'settled', result: 'won' }),
        ],
      }).games,
    ).toEqual([])
  })
})

describe('conflicts', () => {
  const conflicts = (
    legs: Array<ReturnType<typeof leg>>,
    leagues: OutlookInput['leagues'],
  ) =>
    only({ predictions: [prediction('p', legs)], leagues }).conflicts.map(
      (c) => [c.playerId, c.starter.label, c.matchups.map((m) => m.leagueId)],
    )
  const mine = (id: string, team: string) =>
    league('Mine', [starter(id, team)], [])
  const theirs = (id: string, team: string) =>
    league('Theirs', [], [starter(id, team)])

  it('finds an over on their Starter, and an under on the Viewer’s', () => {
    expect(conflicts([tatum()], [theirs('tatum', 'BOS')])).toEqual([
      ['tatum', 'They get', ['Theirs']],
    ])
    expect(conflicts([tatum({ no: true })], [mine('tatum', 'BOS')])).toEqual([
      ['tatum', 'You get', ['Mine']],
    ])
  })

  it('finds none when both pull the same way', () => {
    expect(conflicts([tatum()], [mine('tatum', 'BOS')])).toEqual([])
    expect(conflicts([tatum({ no: true })], [theirs('tatum', 'BOS')])).toEqual(
      [],
    )
  })

  it('judges each league by itself when a Player is on both sides', () => {
    const both = [mine('tatum', 'BOS'), theirs('tatum', 'BOS')]
    expect(conflicts([tatum()], both)).toEqual([
      ['tatum', 'They get', ['Theirs']],
    ])
    const { lines } = only({
      predictions: [prediction('p', [tatum()])],
      leagues: both,
    })
    expect(lines[0].note).toBe('Prediction and Your starter · Opp. starter')
  })

  it('names every league it clashes in, once', () => {
    const second = { ...theirs('tatum', 'BOS'), id: 'Again', name: 'Again' }
    expect(conflicts([tatum()], [theirs('tatum', 'BOS'), second])).toEqual([
      ['tatum', 'They get', ['Theirs', 'Again']],
    ])
  })

  it('needs a Starter: not the bench, nor someone who’s out', () => {
    const with_ = (over: object) => [
      league('Theirs', [], [starter('tatum', 'BOS', over)]),
    ]
    expect(conflicts([tatum()], with_({ starter: false }))).toEqual([])
    expect(
      conflicts([tatum()], with_({ injury: 'OUT', points: null })),
    ).toEqual([])
    // Hurt tonight: what he did still counts for them.
    expect(
      conflicts([tatum()], with_({ injury: 'OUT', points: 22 })),
    ).toHaveLength(1)
    expect(
      conflicts([tatum()], with_({ injury: 'QUESTIONABLE' })),
    ).toHaveLength(1)
  })

  it('goes with the Leg', () => {
    const { conflicts: none } = only({
      predictions: [prediction('p', [pts('tatum', 18.5, 'Jayson Tatum')])],
      leagues: [theirs('tatum', 'BOS')],
    })
    expect(none).toEqual([])
  })

  it('turns round for a stat that costs points', () => {
    const kc = game('KC', 'BUF', [3, 0], { league: 'nfl' })
    const b = {
      ...BOX,
      tables: [
        {
          side: 'away' as const,
          title: 'KC Passing',
          columns: ['C/ATT', 'INT'],
          rows: [
            {
              player: { id: 'mahomes', name: 'Mahomes' },
              note: null,
              sub: false,
              values: ['9/14', 0],
            },
          ],
        },
      ],
    }
    const picked = (leagueOf: typeof mine) =>
      buildOutlook(
        input({
          games: [kc],
          boxes: { [kc.id]: b },
          predictions: [
            prediction('p', [
              leg({
                market: 'PASSINT',
                game: kc,
                box: b,
                strike: 0.5,
                player: 'mahomes',
              }),
            ]),
          ],
          leagues: [leagueOf('mahomes', 'KC')],
        }),
      ).games[0].conflicts.length
    expect(picked(mine)).toBe(1)
    expect(picked(theirs)).toBe(0)
  })

  it('needs the stat to count in a category league', () => {
    const cats = (label: string) =>
      league('Cats', [], [starter('tatum', 'BOS', { points: null })], {
        categories: [category(0, label, 10, 90)],
      })
    expect(conflicts([tatum()], [cats('PTS')])).toHaveLength(1)
    expect(conflicts([tatum()], [cats('BLK')])).toHaveLength(0)
  })

  it('opens both sides', () => {
    const { conflicts: found } = only({
      predictions: [prediction('p', [tatum()], { title: 'Tatum 25+' })],
      leagues: [
        league(
          'Heroes',
          [starter('brunson', 'NYK'), starter('towns', 'NYK')],
          [starter('tatum', 'BOS', { points: 38.5 })],
        ),
      ],
    })
    expect(found).toEqual([
      {
        id: expect.any(String),
        playerId: 'tatum',
        name: 'Jayson Tatum',
        need: { label: 'You need', figure: '6 more', detail: '19 of 25 pts' },
        starter: {
          side: 'opponent',
          label: 'They get',
          value: '38.5',
          detail: 'Luka at Me Now',
        },
        predictions: [
          { id: 'p', title: 'Tatum 25+', cost: 18, chance: '41%', pays: 40 },
        ],
        matchups: [
          {
            leagueId: 'Heroes',
            name: 'Heroes',
            mine: '944.5',
            opponent: '958.0',
            myPlaying: 2,
            theirPlaying: 1,
          },
        ],
      },
    ])
  })
})

describe('category leagues', () => {
  const cats = (
    categories: Array<ReturnType<typeof category>>,
    mine = [
      starter('brunson', 'NYK', {
        name: 'Jalen Brunson',
        points: null,
        dayStats: { 3: 9, 11: 2 },
        dayLine: [
          { label: 'FG', value: '9-17' },
          { label: '3PM', value: '3' },
          { label: 'AST', value: '9' },
          { label: 'PTS', value: '25' },
        ],
      }),
      starter('towns', 'NYK', { points: null, dayStats: { 3: 1, 11: 4 } }),
    ],
  ) =>
    only({
      leagues: [league('Corner 3', mine, [], { categories }, [5, 4])],
    })

  it('asks for one past them, of whoever’s doing it', () => {
    const { lines, matchups } = cats([category(3, 'AST', 88, 91)])
    expect(lines).toMatchObject([
      {
        title: 'Brunson',
        note: 'Corner 3 · AST 88–91',
        figure: '4 more',
        detail: 'to lead AST',
      },
    ])
    expect(matchups[0]).toMatchObject({ mine: '5', opponent: '4' })
    expect(matchups[0].myStarters[0].value).toBe('25 PTS · 3 3PM · 9 AST')
  })

  it.each([
    ['tied: one more takes it', category(3, 'AST', 91, 91), ['1 more']],
    ['already led', category(3, 'AST', 92, 91), []],
    ['out of a night’s reach', category(3, 'AST', 60, 91), []],
    ['a rate', category(19, 'FG%', 0.44, 0.45), []],
    [
      'fewer wins, led: what they can afford',
      category(11, 'TO', 10, 13, true),
      ['2 left'],
    ],
    ['fewer wins, led by one', category(11, 'TO', 12, 13, true), ['0 left']],
    ['fewer wins, tied: nothing to hold', category(11, 'TO', 13, 13, true), []],
    [
      'fewer wins, behind: only theirs to lose',
      category(11, 'TO', 14, 13, true),
      [],
    ],
  ])('%s', (_, c, figures) => {
    expect(cats([c]).matchups[0].categories.map((x) => x.figure)).toEqual(
      figures,
    )
  })

  it('lists the nearest, and keeps the rest for the Game’s own page', () => {
    const { lines, matchups } = cats([
      category(0, 'PTS', 500, 520),
      category(3, 'AST', 88, 91),
    ])
    expect(lines.map((l) => l.detail)).toEqual(['to lead AST'])
    expect(matchups[0].categories.map((c) => c.label)).toEqual(['AST', 'PTS'])
  })

  it('asks pitching of pitchers and hitting of hitters', () => {
    const g = game('NYY', 'RED', [2, 1], { league: 'mlb' })
    const lineup = [
      starter('cole', 'NYY', { slot: 'SP', points: null, dayStats: { 48: 5 } }),
      starter('judge', 'NYY', { slot: 'OF', points: null, dayStats: { 5: 1 } }),
    ]
    const [built] = buildOutlook(
      input({
        games: [g],
        leagues: [
          league('B', lineup, [], {
            sport: 'baseball',
            categories: [category(48, 'K', 20, 21), category(5, 'HR', 3, 3)],
          }),
        ],
      }),
    ).games
    expect(built.matchups[0].categories.map((c) => c.figure)).toEqual([
      '2 more',
      '1 more',
    ])
    expect(built.lines.map((l) => l.title)).toEqual(['cole'])
  })
})

describe('Matchups', () => {
  it('counts only this Game’s Starters, and a bye has one side', () => {
    const l = league(
      'Bye',
      [
        starter('brunson', 'NYK', { points: 41 }),
        starter('bench', 'NYK', { points: 30, starter: false }),
        starter('murray', 'DEN', { points: 12 }),
        starter('unknown', 'NYK', { points: null }),
      ],
      null,
    )
    const { games, stakes } = build({ games: [LATE, G], leagues: [l] })
    // In the order they started, whatever order they came in.
    expect(games.map((g) => [g.gameId, g.matchups[0].mine])).toEqual([
      [G.id, '41.0'],
      [LATE.id, '12.0'],
    ])
    expect(games[0].matchups[0].opponent).toBeNull()
    expect(games[0].lines).toEqual([])
    expect(stakes[0].value).toBe('944.5')
  })

  it('leaves out a league that’s switched off, or without a Matchup', () => {
    const l = league('Off', [starter('brunson', 'NYK')], [])
    expect(
      build({
        leagues: [
          { ...l, enabled: false },
          { ...l, matchup: null },
        ],
      }).games,
    ).toEqual([])
  })

  it.each<[[number, number], string]>([
    [[100, 86.5], 'Up 13.5'],
    [[86.5, 100], 'Down 13.5'],
    [[90, 90], 'Tied'],
  ])('%j reads %s', (scores, value) => {
    const l = league('L', [starter('brunson', 'NYK')], [], {}, scores)
    expect(build({ leagues: [l] }).stakes[0].value).toBe(value)
  })
})

describe('what’s old says so', () => {
  it('marks a price, a Matchup and a Game that stopped arriving', () => {
    const built = build({
      changedAt: new Map([[G.id, ago(40)]]),
      predictions: [prediction('p', [tatum()], { pricedAt: ago(8) })],
      leagues: [league('L', [starter('brunson', 'NYK')], [], { asOf: ago(6) })],
    })
    expect(built.stakes.map((s) => s.staleSince)).toEqual([ago(6), ago(8)])
    expect(built.games[0].staleSince).toBe(ago(40))
    expect(built.games[0].predictions[0].staleSince).toBe(ago(8))
    expect(built.games[0].matchups[0].staleSince).toBe(ago(6))
  })

  it('says nothing of what’s fresh, a break, or a rain delay', () => {
    const at = (minutes: number, status = 'live') =>
      build({
        games: [{ ...G, status }],
        changedAt: new Map([[G.id, ago(minutes)]]),
        predictions: [prediction('p', [tatum()])],
      }).games[0].staleSince
    expect(at(18)).toBeNull()
    expect(at(90, 'delayed')).toBeNull()
  })

  it('doesn’t place yesterday’s Starters in tonight’s Games', () => {
    const l = league('L', [starter('brunson', 'NYK')], [], {
      asOf: ago(24 * 60),
    })
    const built = build({ leagues: [l] })
    expect(built.games).toEqual([])
    expect(built.stakes).toMatchObject([{ id: 'L', staleSince: ago(24 * 60) }])
  })
})

describe('nothing live', () => {
  const later = game('MIN', 'DEN', [0, 0], {
    status: 'scheduled',
    startsAt: '2026-12-06T03:00:00Z',
  })
  const murray = leg({
    market: 'PTS',
    game: later,
    strike: 24.5,
    player: 'murray',
    name: 'Jamal Murray',
  })

  it('says what’s next, a Player once', () => {
    const { games, next } = build({
      games: [later],
      predictions: [
        prediction('c', [
          murray,
          leg({ market: 'GAME', game: later, team: 'DEN' }),
        ]),
        prediction('s', [murray]),
      ],
      leagues: [
        league(
          'L',
          [
            starter('murray', 'DEN'),
            starter('jokic', 'DEN', { name: 'Nikola Jokic' }),
          ],
          [starter('edwards', 'MIN')],
        ),
      ],
    })
    expect(games).toEqual([])
    expect(next.map((n) => [n.title, n.note])).toEqual([
      ['Jamal Murray', 'Combo · Prediction · Your starter'],
      ['Denver win', 'Combo'],
      ['Nikola Jokic', 'Your starter'],
    ])
  })

  it('leaves out what a lost Combo wanted, and postponed Games', () => {
    expect(
      build({
        games: [later],
        predictions: [
          prediction('c', [murray, tatum({ over: { status: 'lost' } })]),
        ],
      }).next,
    ).toEqual([])
    expect(
      build({
        games: [{ ...later, status: 'postponed' }],
        predictions: [prediction('s', [murray])],
      }).next,
    ).toEqual([])
  })

  it('is empty for someone with nothing at all', () => {
    expect(build({ games: [G] })).toEqual({
      asOf: NOW.toISOString(),
      stakes: [],
      games: [],
      next: [],
    })
  })
})
