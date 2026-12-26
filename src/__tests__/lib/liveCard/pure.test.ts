/** A Live Activity card's words, facts and layout, and the shared samples. */

import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import type { CardGame, CardStakeIn } from '@/lib/liveCard/facts'
import type { KeptGame } from '@/lib/liveCard/view'
import { cardLogo, isCloseAndLate, segmentOf } from '@/lib/liveCard/facts'
import { cardStateSchema } from '@/lib/liveCard/schema'
import { buildView, chooseLarge, fitState } from '@/lib/liveCard/view'
import { cardWords } from '@/lib/liveCard/words'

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
  it('are all here', () => expect(files).toHaveLength(13))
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
