import { describe, expect, it } from 'vitest'
import type { PredictionView } from '@/lib/kalshi/read'
import {
  amounts,
  multiplier,
  posterLeg,
  postersOf,
  winnings,
} from '@/lib/kalshi/poster'

type Leg = PredictionView['legs'][number]

const team = (id: string, primary = '#1d428a', secondary = '#f58426') => ({
  id,
  abbreviation: id,
  name: id === 'NYK' ? 'New York Knicks' : id,
  logoUrl: null,
  colors: { primary, secondary },
})

const leg = (over: Partial<Leg> & { score?: [number, number] } = {}): Leg => {
  const { score = [112, 118], ...rest } = over
  return {
    title: 'New York wins',
    side: 'yes',
    status: 'won',
    chance: 1,
    teamId: 'NYK',
    playerId: null,
    playerName: null,
    progress: null,
    game: {
      status: 'final',
      awayTeam: team('BOS', '#007a33', '#ffffff'),
      homeTeam: team('NYK'),
      score: { away: score[0], home: score[1] },
    },
    ...rest,
  } as Leg
}

const won = (over: object = {}) => ({
  status: 'settled' as const,
  result: 'won' as const,
  contracts: 125,
  payout: 125,
  pnl: 114.35,
  entryChance: 0.08,
  legs: [leg()],
  ...over,
})

const said = (
  p: ReturnType<typeof postersOf>,
  of: 'post' | 'hiddenPost' | 'hiddenStory',
) => p![of].marks.flatMap((m) => (m.kind === 'text' ? [m.text] : []))

describe('winnings', () => {
  it('takes the fee out: what was paid and what was made add to the payout', () => {
    const w = winnings(won())!
    expect(w.profit).toBe(114.35)
    expect(w.paid + w.profit).toBeCloseTo(w.payout)
    expect(amounts(w)).toEqual({
      paid: '$10.65',
      payout: '$125.00',
      profit: '+$114.35',
    })
    expect(multiplier(w)).toBe('11.7×')
  })

  it('offers nothing when the profit isn’t certain', () => {
    // Part of it sold, or a Leg settled in between: it didn't pay in full.
    expect(winnings(won({ payout: 80 }))).toBeNull()
    expect(winnings(won({ payout: null }))).toBeNull()
    expect(winnings(won({ pnl: null }))).toBeNull()
    expect(winnings(won({ pnl: 0 }))).toBeNull()
    expect(winnings(won({ pnl: 125 }))).toBeNull()
    expect(winnings(won({ result: 'lost' }))).toBeNull()
    expect(winnings(won({ status: 'closed' }))).toBeNull()
    expect(winnings(won({ status: 'open', result: null }))).toBeNull()
  })

  it('rounds a large one so it still adds up', () => {
    expect(amounts({ paid: 519.5, payout: 13000, profit: 12480.5 })).toEqual({
      paid: '$520',
      payout: '$13,000',
      profit: '+$12,480',
    })
    expect(amounts({ paid: 5.8, payout: 10, profit: 4.2 }).profit).toBe(
      '+$4.20',
    )
  })

  it('never rounds a multiplier up', () => {
    expect(multiplier({ paid: 10, payout: 19.99 })).toBe('1.9×')
    expect(multiplier({ paid: 520, payout: 13000 })).toBe('25×')
    expect(multiplier({ paid: 1, payout: 1234.9 })).toBe('1,234×')
  })
})

describe('posterLeg', () => {
  const words = (l: Leg) => {
    const { name, detail, figure } = posterLeg(l)
    return [name, detail, figure]
  }
  const count = (current: number, target: number) => ({
    current,
    target,
    label: 'pts',
  })

  it('says a Leg in its market’s own few words', () => {
    expect(words(leg())).toEqual(['New York', 'over BOS', '118–112'])
    expect(
      words(
        leg({
          title: 'Boston vs New York Pro Basketball game: New York wins?',
        }),
      ),
    ).toEqual(['New York', 'over BOS', '118–112'])
    expect(words(leg({ title: 'Boston vs New York Winner?' }))).toEqual([
      'New York Knicks',
      'over BOS',
      '118–112',
    ])
    expect(words(leg({ title: 'New York wins by over 3.5 points?' }))).toEqual([
      'New York',
      'by over 3.5',
      '118–112',
    ])
    expect(
      words(
        leg({
          title: 'Jalen Brunson: 30+ points (Protected)',
          progress: count(34, 30),
        }),
      ),
    ).toEqual(['Jalen Brunson', '30+ points', '34'])
    for (const title of [
      'Full Game: Over 220.5 points scored',
      'Over 220.5 points scored',
      'Will there be over 220.5 points scored?',
    ])
      expect(
        words(leg({ title, teamId: null, progress: count(230, 221) })),
      ).toEqual(['Over 220.5 points', 'BOS at NYK', '230'])
    expect(
      words(
        leg({
          title: 'New York over 110.5 points scored',
          progress: count(118, 111),
        }),
      ),
    ).toEqual(['New York', 'over 110.5 points', '118'])
    expect(words(leg({ title: 'AJ Barner: 1st Touchdown' }))).toEqual([
      'AJ Barner',
      '1st Touchdown',
      null,
    ])
    expect(words(leg({ title: 'Something new' }))).toEqual([
      'Something new',
      'BOS at NYK',
      null,
    ])
  })

  it('says which of a city’s two Teams', () => {
    expect(words(leg({ title: 'New York K wins' }))[0]).toBe('New York Knicks')
  })

  it('turns one held on No around', () => {
    const no = (over: object) => words(leg({ side: 'no', ...over }))
    expect(no({ score: [118, 112] })).toEqual([
      'New York',
      'to lose',
      '112–118',
    ])
    expect(
      no({ title: 'Jalen Brunson: 30+ points', progress: count(24, 30) }),
    ).toEqual(['Jalen Brunson', 'under 30 points', '24'])
    expect(
      no({
        title: 'Over 220.5 points scored',
        teamId: null,
        progress: count(201, 221),
      }),
    ).toEqual(['Under 220.5 points', 'BOS at NYK', '201'])
  })

  it('leaves off a number that doesn’t bear the result out', () => {
    // A box score that never came reads 0; a score corrected later.
    expect(
      words(leg({ title: 'A B: 30+ points', progress: count(0, 30) }))[2],
    ).toBeNull()
    expect(words(leg({ score: [118, 112] }))[2]).toBeNull()
    expect(words(leg({ game: null }))).toEqual(['New York', 'to win', null])
  })
})

describe('postersOf', () => {
  it('says the profit first, and no money at all with amounts hidden', () => {
    const p = postersOf(won(), 'Jan 8, 2027')
    expect(said(p, 'post')).toEqual(
      expect.arrayContaining([
        'PROFIT',
        '+$114.35',
        '$10.65 → $125.00',
        '11.7×',
      ]),
    )
    expect(said(p, 'hiddenPost')).toEqual(
      expect.arrayContaining(['WON', '11.7×', 'Got in at 8%']),
    )
    expect(said(p, 'hiddenPost').join(' ')).not.toMatch(/\$|114|125/)
    expect(said(p, 'hiddenStory')).toEqual(said(p, 'hiddenPost'))
    expect(JSON.stringify(p)).not.toMatch(/kalshi|http/i)
    expect([p!.post.height, p!.story.height]).toEqual([1350, 1920])
  })

  it('needs every Leg won', () => {
    expect(postersOf(won({ legs: [] }), 'x')).toBeNull()
    expect(
      postersOf(won({ legs: [leg(), leg({ status: 'pending' })] }), 'x'),
    ).toBeNull()
  })

  it('counts the Legs past the sixth row, and keeps every mark on it', () => {
    for (const n of [1, 2, 5, 6, 7, 30]) {
      const p = postersOf(
        won({ legs: Array.from({ length: n }, () => leg()) }),
        'x',
      )!
      const rows = said(p, 'post').filter((t) => t === 'New York').length
      expect(rows).toBe(n > 6 ? 5 : n)
      expect(said(p, 'post').includes(`+${n - 5} more`)).toBe(n > 6)
      for (const d of [p.post, p.story])
        for (const m of d.marks) {
          expect(m.y).toBeLessThanOrEqual(d.height)
          if (m.kind === 'box')
            expect(m.y + m.height).toBeLessThanOrEqual(d.height)
        }
    }
  })

  it('tells apart two Teams of one color', () => {
    const other = leg({ title: 'Philadelphia wins', teamId: 'PHI' })
    other.game = { ...other.game!, homeTeam: team('PHI', '#1d428a', '#e01234') }
    const p = postersOf(won({ legs: [leg(), other] }), 'x')!
    const fills = p.post.marks.flatMap((m) =>
      m.kind === 'box' && m.width === 1080 ? [m.color] : [],
    )
    expect(fills).toEqual(['#1d428a', '#e01234'])
  })
})
