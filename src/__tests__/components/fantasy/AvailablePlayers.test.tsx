// @vitest-environment happy-dom
/**
 * Available players builds its tables once a render (the count of what's
 * left to show and the tables themselves read the same ones), and shows,
 * searches and pages exactly as before.
 */

import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type * as AvailableView from '@/lib/fantasy/availableView'
import type { AvailablePlayer } from '@/lib/fantasy/freeAgents'
import { AvailablePlayers, SHOWN } from '@/components/fantasy/AvailablePlayers'

const built = vi.hoisted(() => ({ count: 0 }))
vi.mock('@/lib/fantasy/availableView', async (importOriginal) => {
  const actual = await importOriginal<typeof AvailableView>()
  return {
    ...actual,
    availableTables: (...args: Parameters<typeof actual.availableTables>) => {
      built.count++
      return actual.availableTables(...args)
    },
  }
})

afterEach(cleanup)

const player = (i: number, positionId: number): AvailablePlayer => ({
  espnId: i,
  name: `Player ${i}`,
  positionId,
  proTeamId: 1,
  teamAbbrev: 'NYY',
  injury: null,
  owned: 100 - i,
  ownedChange: 0,
  waivers: false,
  projected: null,
})

// Baseball: batters (OF) and pitchers (SP), more of each than one page.
const players = Array.from({ length: SHOWN * 2 + 3 }, (_, i) =>
  player(i + 1, i % 3 === 0 ? 1 : 7),
)
const available = {
  order: 'owned' as const,
  perGame: false,
  categories: [
    { statId: 5, label: 'HR', reverse: false },
    { statId: 47, label: 'ERA', reverse: true },
  ],
  players,
}

describe('AvailablePlayers', () => {
  it('builds its tables once a render, and pages across them', () => {
    built.count = 0
    render(<AvailablePlayers sport="baseball" available={available} />)
    expect(built.count).toBe(1)
    const batters = players.filter((p) => p.positionId !== 1).length
    const pitchers = players.length - batters
    const left = Math.max(0, batters - SHOWN) + Math.max(0, pitchers - SHOWN)
    expect(screen.getByText(`${players.length} players`)).toBeTruthy()
    expect(
      screen.getByRole('button', { name: `Show more (${left})` }),
    ).toBeTruthy()
    expect(screen.getByText('Batters')).toBeTruthy()
    expect(screen.getByText('Pitchers')).toBeTruthy()

    built.count = 0
    fireEvent.change(screen.getByLabelText('Search players'), {
      target: { value: 'Player 1' },
    })
    expect(built.count).toBe(1)
    // "Player 1", "Player 10".."Player 19", …: no page left over.
    expect(screen.queryByRole('button', { name: /Show more/ })).toBeNull()
  })

  it('says whose a rostered Player is, and only offers an Available one', () => {
    const mixed = {
      order: 'owned' as const,
      players: [
        {
          ...player(1, 7),
          name: 'My Star',
          rosteredBy: { teamId: 1, team: 'Dunk Dynasty', mine: true },
        },
        {
          ...player(2, 7),
          name: 'Their Star',
          rosteredBy: { teamId: 2, team: 'Rim Reapers', mine: false },
        },
        {
          ...player(3, 7),
          name: 'Unnamed Team',
          rosteredBy: { teamId: 9, team: null, mine: false },
        },
        { ...player(4, 7), name: 'Free Guy' },
        { ...player(5, 7), name: 'Claim Guy', waivers: true },
      ],
    }
    const onMove = vi.fn()
    const { rerender } = render(
      <AvailablePlayers sport="basketball" available={mixed} onMove={onMove} />,
    )
    expect(screen.getByText('Yours · Dunk Dynasty')).toBeTruthy()
    expect(screen.getByText('Rostered · Rim Reapers')).toBeTruthy()
    expect(screen.getByText('Rostered')).toBeTruthy()
    expect(
      screen
        .getAllByRole('button', { name: /^(Add|Claim) / })
        .map((b) => b.getAttribute('aria-label')),
    ).toEqual(['Add Free Guy', 'Claim Claim Guy'])

    // Without roster moves, who can be picked up is said in words.
    rerender(<AvailablePlayers sport="basketball" available={mixed} />)
    expect(screen.getByText(/· Available$/)).toBeTruthy()
    expect(screen.getByText(/· Waivers$/)).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: /Which players/ }))
    fireEvent.click(screen.getByRole('option', { name: 'Available' }))
    expect(screen.queryByText('Their Star')).toBeNull()
    expect(screen.getByText('2 players')).toBeTruthy()
  })

  it('starts from who can be picked up when filling a place', () => {
    render(
      <AvailablePlayers
        sport="basketball"
        position="SG"
        available={{
          order: 'owned',
          players: [
            {
              ...player(2, 2),
              name: 'Their Star',
              rosteredBy: { teamId: 2, team: 'X', mine: false },
            },
            { ...player(4, 2), name: 'Free Guy' },
          ],
        }}
      />,
    )
    expect(screen.queryByText('Their Star')).toBeNull()
    expect(screen.getByText('Free Guy')).toBeTruthy()
  })

  it('says when who’s rostered couldn’t be read', () => {
    render(
      <AvailablePlayers
        sport="basketball"
        available={{
          order: 'owned',
          rosteredMissing: true,
          players: [player(1, 7)],
        }}
      />,
    )
    expect(screen.getByRole('status').textContent).toContain(
      'Couldn’t read who’s rostered',
    )
  })
})
