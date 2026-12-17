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
    render(
      <AvailablePlayers
        sport="baseball"
        available={available}
        provider="espn"
      />,
    )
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
    fireEvent.change(screen.getByLabelText('Search available players'), {
      target: { value: 'Player 1' },
    })
    expect(built.count).toBe(1)
    // "Player 1", "Player 10".."Player 19", …: no page left over.
    expect(screen.queryByRole('button', { name: /Show more/ })).toBeNull()
  })
})
