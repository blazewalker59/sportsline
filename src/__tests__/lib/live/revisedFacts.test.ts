import { describe, expect, it } from 'vitest'
import type { League, SourcePlay } from '@/lib/model/types'
import { firstFacts, keyFacts, revisedFacts } from '@/lib/live/revisedFacts'

const person = (sourceId: string, role: string) => ({
  sourceId,
  name: `Player ${sourceId}`,
  role,
})

function play(overrides: Partial<SourcePlay> = {}): SourcePlay {
  return {
    kind: 'play',
    key: 'a',
    sequence: 1,
    occurredAt: '2026-10-01T00:00:00Z',
    segmentLabel: 'Q1 12:00',
    score: { away: 0, home: 0 },
    description: 'S.Barkley up the middle for 4 yards',
    playType: 'Rush',
    significance: 'routine',
    side: 'away',
    involved: [person('26', 'rusher')],
    credits: [],
    detail: { type: 'Rush', yards: 4 },
    ...overrides,
  }
}

const factsOf = (league: League, p: SourcePlay, ...before: Array<SourcePlay>) =>
  keyFacts(league, [...before, p]).get(p.key)!

/** What a run of reports of one Play leaves marked. */
function marked(league: League, ...reports: Array<SourcePlay>) {
  let first = factsOf(league, reports[0])
  let out: ReturnType<typeof revisedFacts> = []
  for (const r of reports.slice(1)) {
    const now = factsOf(league, r)
    out = revisedFacts(first, now)
    first = firstFacts(first, now)
  }
  return out
}

describe('revisedFacts', () => {
  it('leaves tacklers, wording and the clock unmarked', () => {
    expect(
      marked(
        'nfl',
        play(),
        play({
          description:
            'S.Barkley up the middle to PHI 29 for 4 yards (M.Evans)',
          segmentLabel: 'Q1 11:58',
          involved: [person('26', 'rusher'), person('91', 'tackler')],
        }),
      ),
    ).toEqual([])
  })

  it('leaves an added or changed assist unmarked', () => {
    const goal = (assist?: string) =>
      play({
        playType: 'goal',
        score: { away: 1, home: 0 },
        detail: {},
        involved: [
          person('34', 'scorer'),
          ...(assist ? [person(assist, 'assist')] : []),
        ],
      })
    expect(marked('nhl', goal(), goal('16'), goal('88'))).toEqual([])
  })

  it('marks yards, the result and who made it', () => {
    expect(
      marked(
        'nfl',
        play(),
        play({
          playType: 'Fumble Recovery (Opponent)',
          detail: { yards: 3 },
          involved: [person('14', 'rusher')],
        }),
      ),
    ).toEqual(['result', 'yards', 'players'])
    expect(
      marked(
        'mlb',
        play({ playType: 'single', detail: null }),
        play({ playType: 'field_error', detail: null }),
      ),
    ).toEqual(['result'])
  })

  it('marks a two rescored as a three, not the plays after it', () => {
    const shot = (n: number) =>
      play({
        playType: 'Jump Shot',
        description: 'Brunson makes a jump shot',
        score: { away: n, home: 0 },
        involved: [person('11', 'shooter')],
      })
    const next = (n: number) =>
      play({ ...shot(n), key: 'b', sequence: 2, score: { away: n, home: 0 } })
    expect(marked('nba', shot(2), shot(3))).toEqual(['score'])
    expect(
      revisedFacts(
        factsOf('nba', next(4), shot(2)),
        factsOf('nba', next(5), shot(3)),
      ),
    ).toEqual([])
  })

  it('leaves a shot renamed the same shot, and marks one that missed', () => {
    const shot = (playType: string, description = 'Hart makes layup') =>
      play({ playType, description, involved: [person('3', 'shooter')] })
    expect(
      marked('nba', shot('Layup Shot'), shot('Driving Layup Shot')),
    ).toEqual([])
    expect(
      marked(
        'nba',
        shot('Layup Shot'),
        shot('Layup Shot', 'Hart misses layup'),
      ),
    ).toEqual(['result'])
  })

  it('leaves a touchdown credited with its extra point unmarked', () => {
    const td = (points: number) => play({ score: { away: points, home: 0 } })
    expect(marked('nfl', td(6), td(7))).toEqual([])
    expect(marked('nfl', td(6), td(8))).toEqual([])
  })

  it('leaves facts filled in late unmarked, then compares against them', () => {
    const bare = play({ involved: [], detail: { yards: null } })
    expect(marked('nfl', bare, play())).toEqual([])
    expect(marked('nfl', bare, play(), play({ detail: { yards: 9 } }))).toEqual(
      ['yards'],
    )
  })

  it('stays marked through a later rewording, and clears when changed back', () => {
    const nine = play({ detail: { yards: 9 } })
    expect(
      marked('nfl', play(), nine, { ...nine, description: 'Reworded' }),
    ).toEqual(['yards'])
    expect(marked('nfl', play(), nine, play())).toEqual([])
  })
})
