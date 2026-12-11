import { describe, expect, it } from 'vitest'
import type { LeaderPlayer, ScoringLeaders } from '@/lib/fantasy/leaders'
import { positionGroups } from '@/components/fantasy/LeadersView'

const leader = (over: Partial<LeaderPlayer> = {}): LeaderPlayer => ({
  espnId: 1,
  name: 'Josh Allen',
  positionId: 1,
  proTeamId: 2,
  teamAbbrev: 'BUF',
  starter: true,
  points: 31.24,
  fantasyTeamId: 3,
  fantasyTeam: 'BB',
  mine: false,
  ...over,
})

describe('positionGroups', () => {
  it('names each position, merging those that share a name', () => {
    const leaders: ScoringLeaders = {
      scoringPeriod: 5,
      players: [],
      categories: [],
      teams: [],
      positions: [
        { positionId: 7, players: [leader({ espnId: 1, points: 3 })] },
        { positionId: 8, players: [leader({ espnId: 2, points: 9 })] },
        { positionId: 1, players: [leader({ espnId: 3, points: 5 })] },
      ],
    }
    expect(
      positionGroups('baseball', leaders).map((g) => [
        g.label,
        g.players.map((p) => p.espnId),
      ]),
    ).toEqual([
      ['OF', [2, 1]],
      ['SP', [3]],
    ])
  })
})
