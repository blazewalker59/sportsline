import { describe, expect, it } from 'vitest'
import { decidingPlay } from '@/lib/lastNight/moments'

type Leg = Parameters<typeof decidingPlay>[0]

const game = (away: number, home: number, status = 'final') =>
  ({
    status,
    awayTeam: { id: 'BOS' },
    homeTeam: { id: 'NYK' },
    score: { away, home },
  }) as Leg['game']
const leg = (over: Partial<Leg>): Leg => ({
  title: 'New York wins',
  side: 'yes',
  status: 'won',
  teamId: 'NYK',
  eventTicker: 'KXNBAGAME-27JAN08BOSNYK',
  game: game(10, 12),
  ...over,
})
const plays = (...scores: Array<[number, number]>) =>
  scores.map(([awayScore, homeScore], n) => ({ n, awayScore, homeScore }))
// New York leads, loses it, takes it back for good at 3.
const BACK = plays([0, 3], [4, 3], [8, 8], [8, 11], [10, 11], [10, 12])

describe('decidingPlay', () => {
  it('is the score after which a winner stayed ahead', () => {
    expect(decidingPlay(leg({}), BACK)?.n).toBe(3)
    // The same Game from the other side, lost.
    expect(
      decidingPlay(
        leg({ title: 'Boston wins', teamId: 'BOS', status: 'lost' }),
        BACK,
      )?.n,
    ).toBe(2)
    expect(
      decidingPlay(
        leg({ title: 'Boston wins', teamId: 'BOS', side: 'no' }),
        BACK,
      )?.n,
    ).toBe(2)
  })

  it('is the one that passed a total or covered a spread', () => {
    const total = leg({
      title: 'Full Game: Over 18.5 points scored',
      teamId: null,
      eventTicker: 'KXNBATOTAL-27JAN08BOSNYK',
    })
    expect(decidingPlay(total, BACK)?.n).toBe(3)
    expect(
      decidingPlay({ ...total, side: 'no', status: 'lost' }, BACK)?.n,
    ).toBe(3)
    expect(
      decidingPlay(
        leg({
          title: 'New York wins by over 1.5 points',
          eventTicker: 'KXNBASPREAD-27JAN08BOSNYK',
        }),
        BACK,
      )?.n,
    ).toBe(5)
  })

  it('says nothing when it isn’t certain', () => {
    // Never turned: an over that never got there.
    expect(
      decidingPlay(
        leg({
          title: 'Over 40.5 points scored',
          teamId: null,
          status: 'lost',
          eventTicker: 'KXNBATOTAL-27JAN08BOSNYK',
        }),
        BACK,
      ),
    ).toBeNull()
    // Plays that stop short of the final score; one settled another way.
    expect(decidingPlay(leg({ game: game(10, 14) }), BACK)).toBeNull()
    expect(decidingPlay(leg({ status: 'lost' }), BACK)).toBeNull()
    expect(decidingPlay(leg({ game: game(10, 12, 'live') }), BACK)).toBeNull()
    expect(decidingPlay(leg({}), [])).toBeNull()
    // A half's market, and a Player's.
    expect(
      decidingPlay(leg({ eventTicker: 'KXNBA1HWINNER-27JAN08BOSNYK' }), BACK),
    ).toBeNull()
    expect(
      decidingPlay(
        leg({
          title: 'Jalen Brunson: 30+ points',
          eventTicker: 'KXNBAPTS-27JAN08BOSNYK',
        }),
        BACK,
      ),
    ).toBeNull()
  })
})
