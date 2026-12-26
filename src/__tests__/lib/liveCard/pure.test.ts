/** A Live Activity card's words, facts and layout, and the shared samples. */

import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import type { CardGame, CardStakeIn } from '@/lib/liveCard/facts'
import type { KeptGame } from '@/lib/liveCard/view'
import type { LegIn } from '@/lib/liveCard/legs'
import type { CardState } from '@/lib/liveCard/schema'
import { appBuild } from '@/lib/liveCard/phones'
import { cardLogo, isCloseAndLate, segmentOf } from '@/lib/liveCard/facts'
import { cardStateSchema } from '@/lib/liveCard/schema'
import { buildView, chooseLarge, fitState } from '@/lib/liveCard/view'
import { cardWords } from '@/lib/liveCard/words'
import {
  cardLegs,
  forRevision,
  lastName,
  shortNames,
  statLine,
  teamName,
} from '@/lib/liveCard/legs'

const NOW = 1_798_326_000_000
const MIN = 60_000
const samples = join(__dirname, 'fixtures')

export const cardGame = (
  id: string,
  over: Partial<CardGame> & { score?: [number, number] } = {},
): CardGame => {
  const { score = [27, 24], ...rest } = over
  return {
    id,
    league: 'nfl',
    status: 'live',
    startsAt: '2026-12-26T18:00:00.000Z',
    sportsDay: '2026-12-26',
    label: 'Q4 1:42',
    away: {
      id: 'a',
      abbr: 'BUF',
      logo: 'nfl/buf',
      color: '#00338D',
      score: score[0],
    },
    home: {
      id: 'h',
      abbr: 'KC',
      logo: 'nfl/kc',
      color: '#E31837',
      score: score[1],
    },
    text: 'Josh Allen 12 yard run',
    ...rest,
  }
}
const kept = (
  id: string,
  stake: Partial<CardStakeIn> = {},
  over: Parameters<typeof cardGame>[1] = {},
  more: Partial<KeptGame> = {},
): KeptGame => ({
  game: cardGame(id, over),
  stake: { prediction: false, starters: 0, followed: false, ...stake },
  rev: 1,
  heardAt: NOW,
  finalAt: null,
  scored: null,
  textAt: NOW,
  ...more,
})

describe('the shared samples', () => {
  const files = readdirSync(samples)
  it('are all here', () => expect(files).toHaveLength(25))
  it.each(files.filter((f) => f !== 'odd.json'))('%s is a state', (f) => {
    const sample: unknown = JSON.parse(readFileSync(join(samples, f), 'utf8'))
    // Exactly: nothing in it the schema doesn't know.
    expect(cardStateSchema.parse(sample)).toEqual(sample)
  })
  it('odd.json is never one', () => {
    const odd: unknown = JSON.parse(
      readFileSync(join(samples, 'odd.json'), 'utf8'),
    )
    expect(cardStateSchema.safeParse(odd).success).toBe(false)
  })
})

describe('a Source’s label', () => {
  it.each([
    ['nfl', 'Q4 1:42', 'Q4', '1:42'],
    ['nba', 'Q4 3.5', 'Q4', '3.5'],
    ['nhl', '2nd 05:40', 'P2', '5:40'],
    ['nhl', 'OT 03:22', 'OT', '3:22'],
    ['cbb', '2OT 1:16', '2OT', '1:16'],
    ['cbb', 'H1 18:31', 'H1', '18:31'],
    ['nfl', 'Halftime', 'Half', null],
    ['nhl', 'End of 2nd', 'End P2', null],
    ['nba', 'End of Q1', 'End Q1', null],
    ['mlb', 'Top 7th', 'Top 7', null],
    ['mlb', 'Bottom 10th', 'Bot 10', null],
    ['nfl', null, null, null],
  ] as const)('%s %s', (league, label, period, clock) => {
    expect(segmentOf(league, label)).toMatchObject({ period, clock })
  })

  it('is close and late in the last five minutes, within a score', () => {
    const late = (over: Parameters<typeof cardGame>[1]) =>
      isCloseAndLate(cardGame('g', over))
    expect(late({})).toBe(true)
    expect(late({ label: 'Q4 5:01' })).toBe(false)
    expect(late({ score: [30, 20] })).toBe(false)
    expect(late({ label: 'Q3 1:42' })).toBe(false)
    expect(late({ status: 'final' })).toBe(false)
    expect(late({ league: 'nhl', label: 'OT 3:22', score: [2, 2] })).toBe(true)
    expect(late({ league: 'mlb', label: 'Top 9th', score: [2, 5] })).toBe(true)
  })
})

describe('a logo', () => {
  const logo = (
    league: Parameters<typeof cardLogo>[0],
    abbreviation: string,
    logoUrl: string | null = null,
  ) => cardLogo(league, { abbreviation, logoUrl })
  it('has ESPN’s name in the four Leagues the app carries', () => {
    expect(
      logo(
        'nba',
        'GSW',
        'https://a.espncdn.com/combiner/i?img=/i/teamlogos/nba/500-dark/gs.png&w=80',
      ),
    ).toBe('nba/gs')
    expect(logo('mlb', 'NYY')).toBe('mlb/nyy')
    expect(logo('mlb', 'CWS')).toBe('mlb/chw')
    expect(logo('nhl', 'TBL')).toBe('nhl/tb')
  })
  it('is null elsewhere', () => {
    expect(
      logo('cfb', 'OSU', 'https://a.espncdn.com/i/teamlogos/ncaa/500/194.png'),
    ).toBeNull()
    expect(logo('nfl', 'BUF')).toBeNull()
  })
})

describe('words', () => {
  const words = (title: string, body = 'Bills win') =>
    cardWords({ title, body })
  it('leave out every amount of money', () => {
    expect(words('PREDICTION · Won +$4.60')).toEqual({
      line: 'Bills win · Won',
      title: 'PREDICTION · Won',
      body: 'Bills win',
    })
    expect(
      words(
        'PREDICTION · Leg hit ✓ Bills win',
        '2 of 3 legs in · Combo · pays $25.00',
      ),
    ).toEqual({
      line: 'Leg hit ✓ Bills win',
      title: 'PREDICTION · Leg hit ✓ Bills win',
      body: '2 of 3 legs in · Combo',
    })
    for (const text of [
      'Combo lost −$1,250.50 · Parlay',
      'Won +$0.50',
      '$5 on it',
    ])
      expect(JSON.stringify(words(text, text))).not.toMatch(/\$|\d/)
  })
  it('drop the source, and say what is final', () => {
    expect(words('FANTASY · Your Allen · Touchdown').line).toBe(
      'Your Allen · Touchdown',
    )
    expect(words('FOLLOWING · Final', 'BUF 27, KC 24').line).toBe(
      'BUF 27, KC 24',
    )
  })
})

describe('the layout', () => {
  it('orders by why, never by clock or score', () => {
    const games = [
      kept('follow', { followed: true }),
      kept('starters', { starters: 2 }, { label: 'Q1 9:00' }),
      kept('done', { prediction: true }, { status: 'final' }, { finalAt: NOW }),
      kept('predicted', { prediction: true }, { label: 'Q1 9:00' }),
    ]
    const ids = (list: Array<KeptGame>) =>
      buildView(
        list,
        { id: 'predicted', since: NOW, holdUntil: 0 },
        null,
        [],
        NOW,
      )!.state.games.map((g) => g.id)
    expect(ids(games)).toEqual(['predicted', 'starters', 'follow', 'done'])
    expect(ids([...games].reverse())).toEqual(ids(games))
  })

  it('counts the live ones that don’t fit', () => {
    const six = Array.from({ length: 6 }, (_, i) =>
      kept(`g${i}`, { followed: true }),
    )
    const { state } = buildView(six, null, null, [], NOW)!
    expect(state.games).toHaveLength(4)
    expect(state.more).toBe(2)
  })

  it('keeps the large Game five minutes unless it ends or a moment lands', () => {
    const quiet = kept('quiet', { followed: true }, { label: 'Q1 9:00' })
    const close = kept('close', { prediction: true })
    const large = { id: 'quiet', since: NOW, holdUntil: 0 }
    expect(chooseLarge(large, [quiet, close], NOW + 4 * MIN)?.id).toBe('quiet')
    expect(chooseLarge(large, [quiet, close], NOW + 5 * MIN)?.id).toBe('close')
    expect(
      chooseLarge(
        { ...large, holdUntil: NOW + 8 * MIN },
        [quiet, close],
        NOW + 6 * MIN,
      )?.id,
    ).toBe('quiet')
    const over = kept(
      'quiet',
      { followed: true },
      { status: 'final' },
      { finalAt: NOW },
    )
    expect(chooseLarge(large, [over, close], NOW + MIN)?.id).toBe('close')
    expect(chooseLarge(large, [], NOW)).toBeNull()
  })

  it('is orange for a minute after a score', () => {
    const g = kept('g', {}, {}, { scored: { side: 'home', at: NOW } })
    const at = (t: number) => buildView([g], null, null, [], t)!.state.line
    expect(at(NOW + 59_000)?.scored).toBe('home')
    expect(at(NOW + MIN)?.scored).toBeNull()
  })

  it('shows a moment until the next Play', () => {
    const moment = { gameId: 'g', line: 'Your Allen · Touchdown', at: NOW }
    const line = (textAt: number, t: number) =>
      buildView([kept('g', {}, {}, { textAt })], null, moment, [], t)!.state
        .line
    expect(line(NOW - 1, NOW + 9 * MIN)).toMatchObject({
      text: moment.line,
      moment: true,
    })
    expect(line(NOW + 30_000, NOW + 40_000)?.moment).toBe(true)
    expect(line(NOW + 30_000, NOW + 61_000)).toMatchObject({ moment: false })
  })

  it('always makes a valid state, under Apple’s limit', () => {
    const stake = {
      kind: 'fantasy' as const,
      name: '🏈'.repeat(28),
      versus: '🏈'.repeat(28),
      mine: '123.4',
      theirs: '123.4',
      value: null,
      url: '/?x='.padEnd(300, 'x'),
    }
    const games = Array.from({ length: 5 }, (_, i) =>
      kept(`${i}`.padEnd(60, 'g'), {}, { text: '🏈'.repeat(200) }),
    )
    const { state } = buildView(games, null, null, [stake, stake], NOW)!
    expect(cardStateSchema.parse(state)).toEqual(state)
    const fitted = fitState(state, 500)
    expect(
      new TextEncoder().encode(JSON.stringify(fitted)).length,
    ).toBeLessThanOrEqual(2_500)
    expect(fitted.games).toHaveLength(4)
    expect(cardStateSchema.parse(fitted)).toEqual(fitted)
  })
})

it('reads the app’s build from either of its User-Agents', () => {
  expect(
    appBuild('Sportsline/202612261842 CFNetwork/3896.400.1 Darwin/27.4.0'),
  ).toBe('202612261842')
  expect(appBuild('sportsline-ios/0.1.0 (build 202612261842)')).toBe(
    '202612261842',
  )
  for (const other of [
    null,
    '',
    'sportsline-mac/0.1.0 (build 5)',
    'Mozilla/5.0 Sportsline/12 ',
    'Sportsline/1.0 CFNetwork/1',
  ])
    expect(appBuild(other)).toBeNull()
})

describe('short names', () => {
  it.each([
    ['Dan Adler', 'Adler'],
    ['Rob Marlow III', 'Marlow'],
    ['Gary York Jr.', 'York'],
    ['Amon St. Brown', 'St. Brown'],
    ['Kyle Van Dawes', 'Van Dawes'],
    ['Sam Gale-Adler', 'Gale-Adler'],
    ['Nene', 'Nene'],
  ])('%s is %s', (name, last) => expect(lastName(name)).toBe(last))

  it('have an initial only where two people share one', () => {
    expect(shortNames(['Jay York', 'Dan Adler', 'Kim York'])).toEqual([
      'J. York',
      'Adler',
      'K. York',
    ])
    expect(shortNames(['Jay York', 'Jay York'])).toEqual(['York', 'York'])
  })

  it('are a Team’s nickname, or a college’s abbreviation', () => {
    const team = (league: Parameters<typeof teamName>[0], name: string) =>
      teamName(league, { name, abbreviation: 'ABC' })
    expect(team('nba', 'Portland Trail Blazers')).toBe('Blazers')
    expect(team('mlb', 'Boston Red Sox')).toBe('Red Sox')
    expect(team('nfl', 'San Francisco 49ers')).toBe('49ers')
    expect(team('cfb', 'Penn State Nittany Lions')).toBe('ABC')
  })
})

describe('Legs', () => {
  const box = (pts: string) =>
    ({
      linescore: {},
      tables: [
        {
          side: 'away',
          title: 'POR Players',
          columns: ['MIN', 'PTS'],
          rows: [
            { player: { id: 'pl_1', name: 'Dan Adler' }, values: ['8', pts] },
          ],
        },
      ],
    }) as unknown as NonNullable<LegIn['game']>['box']
  const leg = (
    over: Partial<LegIn> = {},
    { market = {}, game = {} }: { market?: object; game?: object } = {},
  ): LegIn => ({
    title: 'Dan Adler: 10+ points',
    side: 'yes',
    eventTicker: 'KXNBAPTS-26DEC26PORWAS',
    playerId: 'pl_1',
    playerName: 'Dan Adler',
    teamId: 'tm_a',
    ...over,
    market: {
      status: 'active',
      result: '',
      floorStrike: 9.5,
      yesChance: 0.654,
      ...market,
    },
    game: {
      id: 'gm_1',
      league: 'nba',
      status: 'live',
      score: { away: 60, home: 56 },
      awayTeam: {
        id: 'tm_a',
        name: 'Portland Trail Blazers',
        abbreviation: 'POR',
      },
      homeTeam: { id: 'tm_h', name: 'Washington Wizards', abbreviation: 'WSH' },
      box: box('6'),
      ...game,
    },
  })
  const one = (l: LegIn) => cardLegs([l], 'gm_1').legs[0]
  const spread = (side: 'yes' | 'no', result = '') =>
    leg(
      {
        title: 'Portland wins by over 2.5 points',
        eventTicker: 'KXNBASPREAD-X',
        playerId: null,
        playerName: null,
        side,
      },
      { market: { floorStrike: 2.5, result } },
    )

  it('counts, for either side', () => {
    expect(one(leg())).toEqual({
      name: 'Adler',
      stat: 'pts',
      now: 6,
      target: 10,
      chance: 65,
      state: 'open',
    })
    expect(one(leg({ side: 'no' }))).toEqual({
      name: 'Adler',
      stat: 'under 10 pts',
      now: 6,
      target: null,
      chance: 35,
      state: 'open',
    })
  })

  it('is hit as soon as the count is there, and open again if it’s taken back', () => {
    const at = (pts: string, over = {}, market = {}) =>
      one(leg(over, { market, game: { box: box(pts) } }))
    expect(at('10')).toMatchObject({ now: 10, state: 'hit', chance: null })
    expect(at('9')).toMatchObject({ now: 9, state: 'open', chance: 65 })
    expect(at('9', {}, { result: 'yes', status: 'finalized' })).toMatchObject({
      now: 9,
      state: 'hit',
    })
    expect(at('10', {}, { result: 'no', status: 'finalized' })).toMatchObject({
      state: 'missed',
    })
    expect(at('10', { side: 'no' })).toMatchObject({ state: 'missed' })
    // There before its market stopped: still there.
    expect(at('12', {}, { status: 'closed' })).toMatchObject({ state: 'hit' })
  })

  describe('once its Game is final', () => {
    const cells = (
      title: string,
      columns: Array<string>,
      values: Array<string>,
    ) => ({
      linescore: {},
      tables: [
        {
          side: 'away',
          title,
          columns,
          rows: [{ player: { id: 'pl_1', name: 'A' }, values }],
        },
      ],
    })
    const over = (o: Partial<LegIn> = {}, market = {}, game = {}) =>
      one(
        leg(o, {
          market: { status: 'closed', ...market },
          game: { status: 'final', box: box('6'), ...game },
        }),
      )

    it('fell short, whether or not its market has stopped', () => {
      expect(over()).toMatchObject({ now: 6, state: 'missed', chance: null })
      expect(over({}, { status: 'active' })).toMatchObject({
        state: 'missed',
        chance: null,
      })
      expect(over({ side: 'no' })).toMatchObject({ state: 'hit' })
      expect(over({}, {}, { box: box('10') })).toMatchObject({ state: 'hit' })
      expect(over({ side: 'no' }, {}, { box: box('10') })).toMatchObject({
        state: 'missed',
      })
      // Not before: a Game that's live or held up can go on.
      for (const status of ['live', 'delayed', 'postponed'])
        expect(over({}, {}, { status }).state).toBe('paused')
    })

    it('is as Kalshi says when it does', () => {
      expect(over({}, { result: 'yes' }).state).toBe('hit')
      expect(over({}, { result: 'no' }).state).toBe('missed')
      expect(over({ side: 'no' }, { result: 'yes' }).state).toBe('missed')
      expect(over({}, { result: 'no' }, { box: box('10') }).state).toBe(
        'missed',
      )
    })

    it('waits for Kalshi on someone who never played', () => {
      expect(over({ playerId: 'pl_9' })).toMatchObject({
        now: null,
        state: 'paused',
      })
      expect(over({ playerId: null }).state).toBe('paused')
      expect(over({}, {}, { box: null }).state).toBe('paused')
      for (const min of ['0', '', '--'])
        expect(
          over(
            {},
            {},
            { box: cells('POR Players', ['MIN', 'PTS'], [min, '0']) },
          ).state,
        ).toBe('paused')
      const skater = { eventTicker: 'KXNHLGOAL-X' }
      const nhl = (toi: string) => ({
        league: 'nhl',
        box: cells('X Skaters', ['G', 'TOI'], ['0', toi]),
      })
      expect(over(skater, {}, nhl('00:00')).state).toBe('paused')
      expect(over(skater, {}, nhl('0:09')).state).toBe('missed')
      // In the Game, but not as a pitcher.
      const batting = {
        league: 'mlb',
        box: cells('X Batting', ['AB', 'H'], ['3', '1']),
      }
      expect(over({ eventTicker: 'KXMLBKS-X' }, {}, batting).state).toBe(
        'paused',
      )
      expect(over({ eventTicker: 'KXMLBHIT-X' }, {}, batting).state).toBe(
        'missed',
      )
      // Ran, but caught nothing.
      const rushing = {
        league: 'nfl',
        box: cells('X Rushing', ['CAR', 'YDS'], ['3', '9']),
      }
      expect(over({ eventTicker: 'KXNFLREC-X' }, {}, rushing)).toMatchObject({
        now: 0,
        state: 'missed',
      })
    })

    it('waits for Kalshi on a spread, a total, a winner or part of a Game', () => {
      for (const eventTicker of [
        'KXNBASPREAD-X',
        'KXNBATOTAL-X',
        'KXNBATEAMTOTAL-X',
        'KXNBAGAME-X',
        'KXNBA1HPTS-X',
        'KXNBAFIRSTBASKET-X',
      ])
        for (const side of ['yes', 'no'] as const)
          expect(over({ eventTicker, side }, { floorStrike: 400 }).state).toBe(
            'paused',
          )
    })
  })

  it('names a stat in full', () => {
    const td = {
      title: 'Dan Adler: First Touchdown',
      eventTicker: 'KXNFLFIRSTTD-X',
    }
    const nfl = { market: { floorStrike: null }, game: { league: 'nfl' } }
    expect(one(leg(td, nfl)).stat).toBe('first touchdown')
    expect(one(leg({ ...td, side: 'no' }, nfl)).stat).toBe('no first touchdown')
    expect(
      one(
        leg(
          { eventTicker: 'KXNFLRECYDS-X', side: 'no' },
          { market: { floorStrike: 299.5 }, game: { league: 'nfl' } },
        ),
      ).stat,
    ).toBe('under 300 rec yds')
  })

  it('never settles a spread on the score', () => {
    expect(one(spread('yes'))).toMatchObject({
      name: 'Blazers',
      stat: 'spread',
      now: 4,
      target: 3,
      state: 'open',
    })
    expect(one(spread('no'))).toMatchObject({
      stat: 'not by 3+',
      target: null,
      state: 'open',
    })
    expect(one(spread('yes', 'yes')).state).toBe('hit')
    expect(one(spread('no', 'yes')).state).toBe('missed')
  })

  it('has no count where there’s none to have', () => {
    const nobody = { now: null, state: 'open' }
    expect(one(leg({ playerId: 'pl_9' }))).toMatchObject({
      ...nobody,
      target: 10,
    })
    expect(one(leg({}, { game: { box: null } }))).toMatchObject({
      ...nobody,
      target: 10,
    })
    expect(
      one(
        leg({
          eventTicker: 'KXNBAGAME-X',
          title: 'Portland wins',
          playerId: null,
          playerName: null,
        }),
      ),
    ).toMatchObject({ name: 'Blazers', stat: 'win', target: null, ...nobody })
    expect(
      one(
        leg(
          {
            eventTicker: 'KXNBAFIRSTBASKET-X',
            title: 'Dan Adler: First Basket',
          },
          { market: { floorStrike: null } },
        ),
      ),
    ).toMatchObject({
      name: 'Adler',
      stat: 'first basket',
      target: null,
      ...nobody,
    })
    const total = {
      eventTicker: 'KXNBATOTAL-X',
      title: 'Full Game: Over 219.5 points scored',
      playerId: null,
      playerName: null,
      teamId: null,
    }
    expect(one(leg(total, { market: { floorStrike: 219.5 } }))).toMatchObject({
      name: 'Total',
      stat: 'pts',
      now: 116,
      target: 220,
    })
    expect(
      one(
        leg(total, {
          market: { floorStrike: 219.5 },
          game: { status: 'scheduled' },
        }),
      ).now,
    ).toBeNull()
  })

  it('is void once settled in between, for apps that know it', () => {
    const l = one(
      leg(
        {},
        {
          market: { status: 'finalized', result: 'scalar' },
          game: { status: 'final', box: box('6') },
        },
      ),
    )
    expect(l).toMatchObject({ state: 'void', chance: null })
    const stake = {
      kind: 'prediction',
      name: '',
      versus: null,
      mine: null,
      theirs: null,
      value: '29%',
      url: '',
      legs: [l],
      moreLegs: 0,
    } as CardState['stakes'][number]
    const seen = (revision?: number) => forRevision([stake], revision)[0]
    expect(seen(4).legs![0].state).toBe('void')
    for (const old of [3, undefined])
      expect(seen(old)).toMatchObject({
        value: '29%',
        legs: [{ state: 'paused' }],
      })
  })

  it('is paused when its market stops with no result', () => {
    expect(one(leg({}, { market: { status: 'inactive' } }))).toMatchObject({
      state: 'paused',
      chance: null,
    })
  })

  it('past five, keeps the ones that matter, in their own order', () => {
    const hit = () => leg({}, { market: { result: 'yes' } })
    const elsewhere = () => leg({}, { game: { id: 'gm_2' } })
    const { legs, moreLegs } = cardLegs(
      [
        hit(),
        elsewhere(),
        leg(),
        leg({}, { market: { status: 'inactive' } }),
        leg(),
        leg({}, { market: { result: 'no' } }),
        leg(),
      ],
      'gm_1',
    )
    expect(moreLegs).toBe(2)
    expect(legs.map((l) => l.state)).toEqual([
      'open',
      'open',
      'open',
      'missed',
      'open',
    ])
  })

  it('always fits the contract', () => {
    for (const title of ['x'.repeat(200), '', ': ', 'A: '])
      for (const eventTicker of ['KXNBAPTS-1', 'KXODD', 'KXNBAGAME-1'])
        for (const side of ['yes', 'no'] as const) {
          const l = one(
            leg({
              title,
              eventTicker,
              side,
              playerName: null,
              playerId: null,
              teamId: null,
            }),
          )
          const stake = {
            kind: 'prediction',
            name: '',
            versus: null,
            mine: null,
            theirs: null,
            value: null,
            url: '',
          }
          expect(
            cardStateSchema.shape.stakes.safeParse([
              { ...stake, legs: [l], moreLegs: 0 },
            ]).success,
          ).toBe(true)
        }
  })
})

describe('a Starter’s line', () => {
  const line = (
    league: Parameters<typeof statLine>[0],
    title: string,
    cells: Record<string, string>,
  ) =>
    statLine(
      league,
      {
        linescore: {},
        tables: [
          {
            side: 'home',
            title: `X ${title}`,
            columns: Object.keys(cells),
            rows: [{ player: { id: 'p' }, values: Object.values(cells) }],
          },
        ],
      } as never,
      'p',
    )
  it('suits the sport', () => {
    expect(
      line('nba', 'Players', { MIN: '8', PTS: '2', REB: '4', AST: '0' }),
    ).toBe('2 PTS 4 REB')
    expect(
      line('nba', 'Players', { MIN: '40', PTS: '42', REB: '11', AST: '10' }),
    ).toBe('42 PTS 11 REB 10 AST')
    expect(
      line('nba', 'Players', { MIN: '-', PTS: '0', REB: '0', AST: '0' }),
    ).toBeNull()
    expect(
      line('nfl', 'Passing', {
        'C/ATT': '18/27',
        YDS: '231',
        TD: '2',
        INT: '0',
      }),
    ).toBe('231 YDS 2 TD')
    expect(line('nfl', 'Rushing', { CAR: '12', YDS: '54', TD: '1' })).toBe(
      '12 CAR 54 YDS 1 TD',
    )
    expect(
      line('mlb', 'Batting', {
        AB: '4',
        R: '0',
        H: '2',
        RBI: '1',
        BB: '0',
        K: '0',
      }),
    ).toBe('2-4 1 RBI')
    expect(line('mlb', 'Pitching', { IP: '5.0', K: '6', ER: '2' })).toBe(
      '5.0 IP 6 K 2 ER',
    )
    expect(line('nhl', 'Goalies', { 'SV-SA': '24-26' })).toBe('24 SV')
  })
})

describe('making it fit', () => {
  const longest = JSON.parse(
    readFileSync(join(samples, 'legs-longest.json'), 'utf8'),
  ) as CardState
  const size = (s: CardState) =>
    new TextEncoder().encode(JSON.stringify(s)).length
  it('cuts Starters, then other win chances, then Legs to three', () => {
    const seen: Array<string> = []
    for (let over = 0; over < 900; over += 5) {
      const s = fitState(longest, 3_000 - size(longest) + over)
      expect(cardStateSchema.parse(s)).toEqual(s)
      expect(size(s)).toBeLessThanOrEqual(size(longest) - over)
      const prediction = s.stakes.find((x) => x.kind === 'prediction')
      const legs = prediction?.legs?.length ?? 0
      if (prediction) expect(legs + prediction.moreLegs!).toBe(12)
      const what = `${s.stakes[0]?.starters?.length ?? 0} ${s.games.filter((g) => g.winChance != null).length} ${legs}`
      if (seen.at(-1) !== what) seen.push(what)
    }
    expect(seen).toEqual([
      '3 3 5',
      '2 3 5',
      '1 3 5',
      '0 3 5',
      '0 1 5',
      '0 1 4',
      '0 1 3',
      '0 1 0',
    ])
  })
})
