// @vitest-environment happy-dom
import { cleanup, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { RecentSection, SeasonSection } from '@/components/players/PlayerStats'
import { compareStat, nbaGroup } from '@/lib/players/stats'
import { espnAthleteOverview } from '@/lib/sources/espn/athlete'

vi.mock('@/components/charts/lazy', () => ({ PlayerForm: () => null }))
afterEach(cleanup)

it('keeps PTS beside the right opponent even when ESPN lists it after the five secondary stats', async () => {
  const log = {
    gameLog: {
      events: {
        a: { opponent: { abbreviation: 'NO' } },
        b: { opponent: { abbreviation: 'CHI' } },
      },
      statistics: [
        {
          names: [
            'minutes',
            'totalRebounds',
            'assists',
            'blocks',
            'steals',
            'points',
          ],
          labels: ['MIN', 'REB', 'AST', 'BLK', 'STL', 'PTS'],
          events: [
            { eventId: 'a', stats: ['34', '1', '5', '0', '0', '29'] },
            { eventId: 'b', stats: ['24', '3', '1', '0', '1', '0'] },
          ],
        },
      ],
    },
  }
  const data = await espnAthleteOverview('basketball/nba', '1', null, <T,>() =>
    Promise.resolve(log as T),
  )
  render(<RecentSection recent={data!.recent} form={data!.form} />)
  expect(screen.getAllByRole('columnheader')[1].textContent).toBe('PTS')
  for (const [team, points] of [
    ['NO', '29'],
    ['CHI', '0'],
  ]) {
    const row = screen.getByRole('row', { name: new RegExp(team) })
    expect(within(row).getAllByRole('cell')[0].textContent).toBe(points)
  }
})

it('compares against the position and treats fewer turnovers as better', () => {
  render(
    <SeasonSection
      group={nbaGroup('PG')}
      season={{
        title: 'Stats',
        stats: [
          { label: 'REB', value: '4.0' },
          { label: 'TO', value: '2.1' },
        ],
      }}
    />,
  )
  expect(screen.getByText('REB').parentElement?.textContent).toContain('Strong')
  expect(screen.getByText('TO').parentElement?.textContent).toContain('Weak')
  expect(compareStat(nbaGroup('C'), 'REB', '4.0')?.grade).toBe(-1)
  expect(compareStat(nbaGroup('G'), 'TO', '0.5')?.grade).toBe(1)
  expect(compareStat(nbaGroup(null), 'PTS', '20')).toBeNull()
  expect(compareStat('guards', 'FG%', '—')).toBeNull()
})
