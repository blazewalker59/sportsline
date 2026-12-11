import { describe, expect, it } from 'vitest'
import basketball from '../../fixtures/fantasy/basketball-category-matchup.json'
import type { MatchupView, WireLeague } from '@/lib/fantasy/matchup'
import { sideRecord } from '@/components/fantasy/format'
import { readMatchup } from '@/lib/fantasy/matchup'

describe('sideRecord', () => {
  const view = (mine: number, theirs: number, ties: number) =>
    ({
      mine: { score: mine },
      opponent: { score: theirs },
      ties,
    }) as MatchupView

  it('reads each side’s categories won, lost and tied, from that side', () => {
    expect(sideRecord(view(0, 0, 9), 'mine')).toBe('0–0–9')
    expect(sideRecord(view(0, 0, 9), 'opponent')).toBe('0–0–9')
    expect(sideRecord(view(5, 3, 1), 'mine')).toBe('5–3–1')
    expect(sideRecord(view(5, 3, 1), 'opponent')).toBe('3–5–1')
    // No ties: just won and lost.
    expect(sideRecord(view(6, 3, 0), 'opponent')).toBe('3–6')
  })

  it('matches a real Matchup’s tally', () => {
    const real = readMatchup(
      'basketball',
      basketball as unknown as WireLeague,
      1,
    )!
    expect(sideRecord(real, 'mine')).toBe('8–1')
    expect(sideRecord(real, 'opponent')).toBe('1–8')
  })
})
