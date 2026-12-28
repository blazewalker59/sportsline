// @vitest-environment happy-dom
/**
 * Who's on the court is lit across their whole row, Starter or bench, and
 * said; someone whose Game is only on isn't, nor marked in any other way.
 */
import { cleanup, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import type { LineupPlayer } from '@/lib/fantasy/matchup'
import type { GameSummary } from '@/lib/model/timeline'
import { CategoryLineup } from '@/components/fantasy/CategoryLineup'
import { LineupRows } from '@/components/fantasy/Lineup'

afterEach(cleanup)

const game = (status: string): GameSummary =>
  ({
    id: 'gm_1',
    league: 'nba',
    sportsDay: '2026-12-17',
    status,
    startsAt: '2026-12-18T00:00:00Z',
    awayTeam: { id: 'tm_den', abbreviation: 'DEN', logoUrl: null },
    homeTeam: { id: 'tm_lal', abbreviation: 'LAL', logoUrl: null },
    score: { away: 50, home: 48 },
    situation: {
      segmentLabel: 'Q3 5:12',
      detail: { onCourt: ['pl_jokic', 'pl_watson'] },
    },
  }) as unknown as GameSummary

const player = (id: string, name: string, starter: boolean): LineupPlayer =>
  ({
    espnId: name.length,
    name,
    slot: starter ? 'C' : 'Bench',
    starter,
    positionId: 5,
    points: 20,
    projected: null,
    injury: null,
    playerId: id,
    headshot: null,
    teamId: 'tm_den',
    teamAbbrev: 'DEN',
    dayLine: null,
    dayStats: { 0: 20 },
  }) as unknown as LineupPlayer

const lineup = [
  player('pl_jokic', 'Nikola Jokic', true),
  player('pl_murray', 'Jamal Murray Jr', true),
  player('pl_watson', 'Peyton Watson III', false),
]

describe('a category league', () => {
  const show = (status: string) =>
    render(
      <CategoryLineup
        sport="basketball"
        categories={[{ statId: 0, label: 'PTS', reverse: false }]}
        mine={{ abbrev: 'ME', name: 'Mine' }}
        opponent={null}
        lineups={{ mine: lineup, theirs: [] }}
        games={[game(status)]}
        knowsGames
      />,
    )
  const lit = (name: string) =>
    screen.getByText(name).closest('tr')!.classList.contains('on-court')

  it('lights the row of who is on the court, the bench too', () => {
    const { container } = show('live')
    expect(lit('Nikola Jokic')).toBe(true)
    expect(lit('Peyton Watson III')).toBe(true)
    expect(lit('Jamal Murray Jr')).toBe(false)
    expect(
      screen.getByRole('rowheader', { name: 'Nikola Jokic: on the court' }),
    ).toBeTruthy()
    expect(container.querySelector('.led')).toBeNull()
  })

  it.each(['final', 'scheduled', 'delayed'])('lights no one: %s', (status) => {
    const { container } = show(status)
    expect(container.querySelector('.on-court')).toBeNull()
  })
})

describe('a points league', () => {
  it('lights the cell of who is on the court, on either side', () => {
    const { container } = render(
      <LineupRows
        sport="basketball"
        mine={[lineup[0], lineup[1]]}
        theirs={[lineup[1], lineup[2]]}
        games={[game('live')]}
      />,
    )
    const cells = [...container.querySelectorAll('.on-court')]
    expect(cells.map((c) => c.getAttribute('aria-label'))).toEqual([
      'Nikola Jokic: on the court',
      'Peyton Watson III: on the court',
    ])
    expect(cells.map((c) => c.classList.contains('on-court--right'))).toEqual([
      false,
      true,
    ])
    expect(screen.queryByLabelText('In play')).toBeNull()
  })
})
