/** What a Leg still needs, at and around every threshold. */

import { describe, expect, it } from 'vitest'
import { box, game, hoops, leg } from './fixtures'
import type { LegIn } from './fixtures'
import { legStanding, legTitle } from '@/lib/outlook/leg'

const standing = (l: LegIn) => legStanding(leg(l), l.box ?? null)
const reads = (l: LegIn) => {
  const s = standing(l)
  return s.state === 'open' ? [s.figure, s.detail] : s.state
}
const bosNyk = (away = 88, home = 91, over = {}) =>
  game('BOS', 'NYK', [away, home], over)

/** Brunson 30+ points (or No on it) with `points` so far. */
const brunson = (points: number, over: Partial<LegIn> = {}): LegIn => ({
  market: 'PTS',
  game: bosNyk(),
  box: hoops({}, { brunson: [30, points] }),
  strike: 29.5,
  player: 'brunson',
  name: 'Jalen Brunson',
  ...over,
})

describe('a Player’s over', () => {
  it('counts to the threshold and goes at it', () => {
    expect(reads(brunson(0))).toEqual(['30 more', '0 of 30 pts'])
    expect(reads(brunson(24))).toEqual(['6 more', '24 of 30 pts'])
    expect(reads(brunson(29))).toEqual(['1 more', '29 of 30 pts'])
    expect(reads(brunson(30))).toBe('hit')
    expect(reads(brunson(41))).toBe('hit')
  })

  it('comes back when a correction takes points away', () => {
    expect(reads(brunson(30))).toBe('hit')
    expect(reads(brunson(28))).toEqual(['2 more', '28 of 30 pts'])
  })

  it('reads the line from the title when the market has no strike', () => {
    expect(
      reads(brunson(24, { strike: undefined, title: 'Jalen Brunson: 30+' })),
    ).toEqual(['6 more', '24 of 30 pts'])
  })

  it('says how far along it is', () => {
    expect(standing(brunson(15))).toMatchObject({ share: 0.5 })
  })
})

describe('a Player’s under', () => {
  const under = (points: number, over: Partial<LegIn> = {}) =>
    brunson(points, { no: true, ...over })

  it('counts down what’s left before it’s lost', () => {
    expect(reads(under(21))).toEqual(['8 left', '21 pts so far'])
    // 29 still wins under 29.5; one more doesn't.
    expect(reads(under(29))).toEqual(['0 left', '29 pts so far'])
    expect(reads(under(30))).toBe('dead')
  })

  it('is over the moment the Game is, one way or the other', () => {
    const final = { game: bosNyk(88, 91, { status: 'final' }) }
    expect(reads(under(29, final))).toBe('hit')
    expect(reads(under(30, final))).toBe('dead')
    expect(reads(brunson(29, final))).toBe('dead')
    expect(reads(brunson(30, final))).toBe('hit')
  })
})

describe('Kalshi’s word', () => {
  it('beats the count', () => {
    expect(reads(brunson(24, { over: { status: 'won' } }))).toBe('hit')
    expect(reads(brunson(24, { over: { status: 'lost' } }))).toBe('dead')
  })

  it('is neither for one that settled in between', () => {
    expect(reads(brunson(0, { over: { settled: 'between' } }))).toBe('out')
  })
})

describe('what can’t be counted', () => {
  it('has only its chance, never a made-up 0', () => {
    // No box score yet.
    expect(reads(brunson(0, { box: null }))).toEqual([null, '41%'])
    // A box score without them in it.
    expect(reads(brunson(0, { box: hoops({}, { towns: [30, 20] }) }))).toEqual([
      null,
      '41%',
    ])
    // A market we don't follow.
    expect(
      reads({
        market: '1QTOTAL',
        game: bosNyk(),
        title: 'First quarter: Over 55.5 points',
        strike: 55.5,
      }),
    ).toEqual([null, '41%'])
  })

  it('is Kalshi’s to settle once the Game is over', () => {
    const final = bosNyk(88, 91, { status: 'final' })
    // Never played: Kalshi may refund it.
    const dnp = hoops({}, { brunson: [0, 0] })
    expect(reads(brunson(0, { game: final, box: dnp }))).toBe('out')
    expect(reads(brunson(0, { game: final, box: dnp, no: true }))).toBe('out')
    expect(reads(brunson(0, { game: final, box: null }))).toBe('out')
  })

  it('needs nothing of a postponed Game', () => {
    const off = bosNyk(0, 0, { status: 'postponed' })
    expect(reads(brunson(0, { game: off }))).toBe('out')
  })
})

describe('yards, which can be lost again', () => {
  const kc = game('KC', 'BUF', [10, 7], { league: 'nfl' })
  const rush = (yards: number, no = false, g = kc): LegIn => ({
    market: 'RSHYDS',
    game: g,
    box: box('Rushing', ['CAR', 'YDS', 'TD'], [['pacheco', [12, yards, 0]]]),
    strike: 69.5,
    player: 'pacheco',
    no,
  })
  it('leaves the list past the line without calling an under lost', () => {
    expect(reads(rush(69))).toEqual(['1 more', '69 of 70 rush yds'])
    expect(reads(rush(70))).toBe('hit')
    expect(reads(rush(70, true))).toBe('out')
    expect(reads(rush(69, true))).toEqual(['0 left', '69 rush yds so far'])
    expect(reads(rush(70, true, { ...kc, status: 'final' }))).toBe('dead')
  })
  it('reads a loss below nothing', () => {
    expect(reads(rush(-3))).toEqual(['73 more', '-3 of 70 rush yds'])
  })
})

describe('baseball, where nobody comes back in', () => {
  const g = game('NYY', 'RED', [2, 1], { league: 'mlb' })
  const cole = (rows: Array<string>, k: number, no = false): LegIn => ({
    market: 'KS',
    game: g,
    box: box(
      'Pitching',
      ['IP', 'K'],
      rows.map((id) => [id, ['5.0', id === 'cole' ? k : 0]]),
    ),
    strike: 6.5,
    player: 'cole',
    no,
  })
  it('ends a pitcher’s count when another takes over', () => {
    expect(reads(cole(['cole'], 5))).toEqual(['2 more', '5 of 7 K'])
    expect(reads(cole(['cole', 'weaver'], 5))).toBe('dead')
    expect(reads(cole(['cole', 'weaver'], 5, true))).toBe('hit')
    expect(reads(cole(['cole', 'weaver'], 7))).toBe('hit')
    expect(reads(cole(['cole', 'weaver'], 7, true))).toBe('dead')
    // The reliever is still in.
    expect(reads(cole(['fried', 'cole'], 5))).toEqual(['2 more', '5 of 7 K'])
  })
  it('ends a batter’s count when he’s replaced, not when he isn’t', () => {
    const judge = (subbed: boolean): LegIn => ({
      market: 'HITS',
      game: g,
      box: box(
        'Batting',
        ['AB', 'H'],
        [
          ['judge', [3, 1]],
          ['next', [1, 0], subbed],
        ],
      ),
      strike: 1.5,
      player: 'judge',
    })
    expect(reads(judge(false))).toEqual(['1 more', '1 of 2 hits'])
    expect(reads(judge(true))).toBe('dead')
  })
})

describe('totals', () => {
  const total = (
    points: [number, number],
    over: Partial<LegIn> = {},
  ): LegIn => ({
    market: 'TOTAL',
    game: game('MIN', 'DEN', points),
    strike: 224.5,
    ...over,
  })
  it('over and under meet at the line', () => {
    expect(reads(total([19, 24]))).toEqual(['182 more', '43 of 225 pts'])
    expect(reads(total([19, 24], { no: true }))).toEqual([
      '181 left',
      '43 so far',
    ])
    expect(reads(total([112, 112]))).toEqual(['1 more', '224 of 225 pts'])
    expect(reads(total([112, 112], { no: true }))).toEqual([
      '0 left',
      '224 so far',
    ])
    expect(reads(total([112, 113]))).toBe('hit')
    expect(reads(total([112, 113], { no: true }))).toBe('dead')
  })
  it('keeps going in overtime', () => {
    const ot = game('MIN', 'DEN', [110, 110], {
      situation: { segmentLabel: 'OT 3:10', detail: { league: 'nba' } },
    })
    expect(reads(total([0, 0], { game: ot, no: true }))).toEqual([
      '4 left',
      '220 so far',
    ])
  })
  it('counts one team’s own', () => {
    const own: LegIn = {
      market: 'TEAMTOTAL',
      game: bosNyk(88, 91),
      strike: 109.5,
      team: 'NYK',
    }
    expect(reads(own)).toEqual(['19 more', '91 of 110 pts'])
    expect(reads({ ...own, no: true })).toEqual(['18 left', '91 so far'])
  })
})

describe('spreads', () => {
  // New York by over 3.5: they need 4.
  const spread = (lead: number, no = false, status = 'live'): LegIn => ({
    market: 'SPREAD',
    game: bosNyk(90, 90 + lead, { status }),
    strike: 3.5,
    team: 'NYK',
    no,
  })
  it('reads the favorite’s side', () => {
    expect(reads(spread(3))).toEqual(['1 more', 'Up 3'])
    expect(reads(spread(-2))).toEqual(['6 more', 'Down 2'])
    expect(reads(spread(0))).toEqual(['4 more', 'Tied'])
    expect(reads(spread(4))).toEqual(['Up 4', '0 to spare'])
    expect(reads(spread(9))).toEqual(['Up 9', '5 to spare'])
  })
  it('reads the other side as that team’s own', () => {
    expect(reads(spread(3, true))).toEqual(['Down 3', '0 to spare'])
    expect(reads(spread(4, true))).toEqual(['1 more', 'Down 4'])
    expect(reads(spread(-2, true))).toEqual(['Up 2', '5 to spare'])
  })
  it('never leaves while the Game is on, and is decided when it’s over', () => {
    expect(reads(spread(4, false, 'final'))).toBe('hit')
    expect(reads(spread(3, false, 'final'))).toBe('dead')
    expect(reads(spread(3, true, 'final'))).toBe('hit')
    expect(reads(spread(4, true, 'final'))).toBe('dead')
  })
})

describe('winners', () => {
  const win = (lead: number, no = false, over = {}): LegIn => ({
    market: 'GAME',
    game: bosNyk(90, 90 + lead, over),
    team: 'NYK',
    no,
  })
  it('says the lead, from the side that has to win', () => {
    expect(reads(win(3))).toEqual(['Up 3', null])
    expect(reads(win(0))).toEqual(['Tied', null])
    expect(reads(win(-4))).toEqual(['Down 4', null])
    expect(reads(win(3, true))).toEqual(['Down 3', null])
  })
  it('is still open while held up', () => {
    expect(reads(win(3, false, { status: 'delayed' }))).toEqual(['Up 3', null])
  })
  it('is decided by the final score, but for a tie', () => {
    expect(reads(win(3, false, { status: 'final' }))).toBe('hit')
    expect(reads(win(-3, false, { status: 'final' }))).toBe('dead')
    expect(reads(win(-3, true, { status: 'final' }))).toBe('hit')
    expect(reads(win(0, false, { status: 'final' }))).toBe('out')
  })
})

describe('what a Leg is called', () => {
  const called = (l: LegIn, who: string | null = null) => legTitle(leg(l), who)
  const g = bosNyk()
  it.each<[string, LegIn, string | null]>([
    ['Brunson 30+ pts', brunson(1), 'Brunson'],
    ['Brunson under 29.5 pts', brunson(1, { no: true }), 'Brunson'],
    ['New York win', { market: 'GAME', game: g, team: 'NYK' }, null],
    // No on Boston is New York, and wears its mark.
    ['New York win', { market: 'GAME', game: g, team: 'BOS', no: true }, null],
    [
      'New York −3.5',
      { market: 'SPREAD', game: g, team: 'NYK', strike: 3.5 },
      null,
    ],
    [
      'Boston +3.5',
      { market: 'SPREAD', game: g, team: 'NYK', strike: 3.5, no: true },
      null,
    ],
    ['Over 224.5', { market: 'TOTAL', game: g, strike: 224.5 }, null],
    [
      'Under 224.5',
      { market: 'TOTAL', game: g, strike: 224.5, no: true },
      null,
    ],
    [
      'New York 110+ pts',
      { market: 'TEAMTOTAL', game: g, strike: 109.5, team: 'NYK' },
      null,
    ],
    // Two from one city go by their nicknames.
    [
      'Clippers win',
      { market: 'GAME', game: game('LAL', 'LAC', [1, 2]), team: 'LAC' },
      null,
    ],
    [
      'DUKE win',
      {
        market: 'GAME',
        game: game('DUKE', 'UNC', [1, 2], { league: 'cbb' }),
        team: 'DUKE',
      },
      null,
    ],
    [
      'Not: Anyone: First basket',
      {
        market: 'FIRSTBASKET',
        game: g,
        title: 'Anyone: First basket',
        no: true,
      },
      null,
    ],
  ])('%s', (words, l, who) => {
    expect(called(l, who)).toBe(words)
  })
})
