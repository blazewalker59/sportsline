// @vitest-environment happy-dom
import { cleanup, fireEvent, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderScreen, viewerState } from '../screenHarness'
import type { FollowEntry } from '@/lib/viewer/server'
import type { League } from '@/lib/model/types'
import type { Standings } from '@/lib/standings/server'
import { StandingsScreen } from '@/components/standings/StandingsScreen'
import { TeamStanding } from '@/components/standings/TeamStanding'

const server = vi.hoisted(() => ({ getStandings: vi.fn() }))
vi.mock('@/lib/standings/server', () => server)
vi.mock('@/lib/ops/useClientErrors', () => ({ sendClientError: vi.fn() }))
vi.mock('@/components/layout/AppHeader', () => ({
  AppHeader: () => <header>Sportsline</header>,
}))

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

const team = (
  key: string,
  conference: string,
  over: Partial<Standings['teams'][number]> = {},
): Standings['teams'][number] => ({
  key,
  teamId: `tm_${key}`,
  name: `City ${key}`,
  shortName: key,
  abbreviation: key,
  logoUrl: null,
  colors: null,
  record: '2–1',
  conferenceRecord: null,
  points: null,
  streak: 'W1',
  clinched: null,
  conference: { name: conference, rank: 1 },
  division: null,
  overallRank: null,
  apRank: null,
  ...over,
})
const table = (name: string, keys: Array<string>, after?: number) => ({
  name,
  rows: keys.map((key, i) => ({
    key,
    rank: i + 1,
    gamesBack: i === 0 ? '–' : String(i),
  })),
  cuts: after ? [{ after, label: 'Playoffs' }] : [],
})

const NBA: Standings = {
  league: 'nba',
  season: '2026-27',
  teams: [
    team('Celtics', 'East', { clinched: 'in' }),
    team('Heat', 'East', { teamId: null, clinched: 'out' }),
    team('Spurs', 'West'),
    team('Nuggets', 'West', {
      conference: { name: 'West', rank: 2 },
      division: { name: 'Northwest', rank: 3 },
      overallRank: 11,
    }),
  ],
  views: [
    {
      id: 'conference',
      label: 'Conference',
      tables: [
        table('East', ['Celtics', 'Heat']),
        table('West', ['Spurs', 'Nuggets'], 1),
      ],
    },
    {
      id: 'overall',
      label: 'Overall',
      tables: [table('Overall', ['Spurs', 'Celtics', 'Nuggets', 'Heat'])],
    },
  ],
}
const CFB: Standings = {
  league: 'cfb',
  season: '2026',
  teams: [team('Miami', 'ACC'), team('Georgia', 'SEC')],
  views: [
    {
      id: 'conference',
      label: 'Conference',
      tables: [table('ACC', ['Miami']), table('SEC', ['Georgia'])],
    },
  ],
}

const show = (league: League, teamId?: string, follows: Array<string> = []) =>
  renderScreen(() => <StandingsScreen league={league} teamId={teamId} />, {
    viewer: viewerState({
      follows: follows.map(
        (id) => ({ follow: { kind: 'team', teamId: id } }) as FollowEntry,
      ),
    }),
  })
const tables = () =>
  screen.getAllByRole('table').map((t) => t.getAttribute('aria-label'))

describe('StandingsScreen', () => {
  it('shows each conference, its playoff line, and links to every Team it knows', async () => {
    server.getStandings.mockResolvedValue(NBA)
    show('nba')
    const west = await screen.findByRole('table', { name: 'West' })
    expect(tables()).toEqual(['East', 'West'])
    const rows = within(west)
      .getAllByRole('row')
      .map((r) => r.textContent)
    expect(rows).toEqual([
      'WestW-LGBSTRK',
      '1Spurs2–1–W1',
      'Playoffs',
      '2Nuggets2–11W1',
    ])
    expect(
      screen.getByRole('link', { name: /Spurs/ }).getAttribute('href'),
    ).toBe('/teams/tm_Spurs')
    expect(screen.getByRole('link', { name: /Celtics clinched/ })).toBeTruthy()
    expect(screen.queryByRole('link', { name: /Heat/ })).toBeNull()
    expect(screen.getByText('eliminated')).toBeTruthy()
    fireEvent.click(screen.getByRole('radio', { name: 'Overall' }))
    expect(tables()).toEqual(['Overall'])
  })

  it('from a Team, puts its conference first and marks it', async () => {
    server.getStandings.mockResolvedValue(NBA)
    show('nba', 'tm_Nuggets')
    await screen.findByRole('table', { name: 'West' })
    expect(tables()).toEqual(['West', 'East'])
    expect(document.querySelector('tr[aria-current]')?.textContent).toContain(
      'Nuggets',
    )
  })

  it('shows a college conference at a time, a followed Team’s at first', async () => {
    server.getStandings.mockResolvedValue(CFB)
    show('cfb', undefined, ['tm_Georgia'])
    await screen.findByRole('table', { name: 'SEC' })
    expect(tables()).toEqual(['SEC'])
    fireEvent.click(screen.getByRole('button', { name: 'ACC' }))
    expect(tables()).toEqual(['ACC'])
  })

  it('says a failed read failed, and tries again', async () => {
    server.getStandings
      .mockRejectedValueOnce(new Error('down'))
      .mockResolvedValueOnce(NBA)
    show('nba')
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }))
    expect(await screen.findByRole('table', { name: 'West' })).toBeTruthy()
  })
})

describe('TeamStanding', () => {
  it('says where the Team stands, on the way to the rest', async () => {
    server.getStandings.mockResolvedValue(NBA)
    renderScreen(() => <TeamStanding league="nba" teamId="tm_Nuggets" />)
    const link = await screen.findByRole('link')
    expect(link.textContent).toContain(
      '2nd in West · 3rd in Northwest · 11th overall',
    )
    expect(link.getAttribute('href')).toBe('/standings/nba?team=tm_Nuggets')
  })
})
