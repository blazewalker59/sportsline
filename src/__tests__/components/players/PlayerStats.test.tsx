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
          labels: [
            'MIN',
            'REB',
            'AST',
            'BLK',
            'STL',
            'PTS',
            'FG',
            'FTM',
            'FTA',
          ],
          events: [
            {
              eventId: 'a',
              stats: ['34', '1', '5', '0', '0', '29', '10-19', '9', '10'],
            },
            { eventId: 'b', stats: ['24', '3', '1', '0', '1', '0', '0-3'] },
          ],
        },
      ],
    },
  }
  const data = await espnAthleteOverview('basketball/nba', '1', null, <T,>() =>
    Promise.resolve(log as T),
  )
  render(<RecentSection recent={data!.recent} form={data!.form} />)
  expect(
    screen.getAllByRole('columnheader').map((th) => th.textContent),
  ).toEqual(['Game', 'MIN', 'PTS', 'REB', 'AST', 'BLK', 'STL', 'FG', 'FT'])
  for (const [team, ...stats] of [
    ['NO', '34', '29', '1', '5', '0', '0', '10/19', '9/10'],
    ['CHI', '24', '0', '3', '1', '0', '1', '0/3', '—'],
  ]) {
    const row = screen.getByRole('row', { name: new RegExp(team) })
    expect(
      within(row)
        .getAllByRole('cell')
        .map((td) => td.textContent),
    ).toEqual(stats)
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
