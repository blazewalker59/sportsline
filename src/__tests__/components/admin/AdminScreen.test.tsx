// @vitest-environment happy-dom
import { cleanup, fireEvent, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { QueryClient } from '@tanstack/react-query'
import { isNotFound, notFound } from '@tanstack/react-router'
import { forever, renderScreen } from '../screenHarness'
import type { AccountUsage, OpsHealth, UsageTotals } from '@/lib/ops/server'
import { AdminScreen } from '@/components/admin/AdminScreen'
import { Route } from '@/routes/admin'

// Server functions are Start RPC stubs a test can't serve, so the module
// is replaced: each fn answers like the server would.
const server = vi.hoisted(() => ({
  getUsageTotals: vi.fn(),
  getAccounts: vi.fn(),
  getOpsHealth: vi.fn(),
}))
vi.mock('@/lib/ops/server', () => server)
vi.mock('@/lib/ops/useClientErrors', () => ({ sendClientError: vi.fn() }))
vi.mock('@/components/layout/AppHeader', () => ({
  AppHeader: () => <header>Sportsline</header>,
}))

const totals: UsageTotals = {
  accounts: 2,
  joined: 1,
  active7: 1,
  active30: 2,
  weeks: [
    { from: '2026-12-15', count: 0 },
    { from: '2026-12-22', count: 1 },
  ],
}
const account = (over: Partial<AccountUsage> = {}): AccountUsage => ({
  name: 'Sam Rivera',
  email: 'sam@example.com',
  joined: '2025-11-02',
  active: '2026-12-28',
  clients: {
    web: '2026-12-27',
    mac: '2026-12-28',
    iphone: null,
    agents: '2026-12-01',
  },
  connections: { kalshi: 'ok', espn: 'failing', sleeper: 'none' },
  alerts: true,
  ...over,
})
const health: OpsHealth = {
  jobs: [
    {
      name: 'espn',
      state: 'stale',
      viewers: 4,
      troubled: 1,
      lastOkAt: null,
      lastError: 'ESPN 401',
      lastDurationMs: 800,
      runs: 9021,
      failures: 140,
    },
  ],
  errors: [],
  errorKinds: 0,
  alertKinds: 0,
  sockets: null,
}

function answer() {
  server.getUsageTotals.mockResolvedValue(totals)
  server.getAccounts.mockResolvedValue({
    today: '2026-12-28',
    accounts: [account()],
    next: null,
  })
  server.getOpsHealth.mockResolvedValue(health)
}

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

describe('AdminScreen', () => {
  it('holds the page’s shape while it loads', async () => {
    for (const fn of Object.values(server)) fn.mockReturnValue(forever())
    renderScreen(AdminScreen)
    expect(
      await screen.findAllByRole('status', { name: 'Loading' }),
    ).toHaveLength(3)
  })

  it('shows an account’s days, clients, connections and Alerts', async () => {
    answer()
    renderScreen(AdminScreen)
    const row = (await screen.findByText('Sam Rivera')).closest('li')!
    const read = Object.fromEntries(
      within(row)
        .getAllByRole('term')
        .map((dt) => [dt.textContent, dt.nextElementSibling?.textContent]),
    )
    expect(read).toEqual({
      Joined: 'Nov 2025',
      Seen: 'Today',
      Web: 'Yesterday',
      Mac: 'Today',
      iPhone: '–',
      Agents: 'Dec 1',
      Kalshi: 'Yes',
      ESPN: 'Failing',
      Sleeper: 'No',
      Alerts: 'On',
    })
  })

  it('counts whose syncs are down, never whose', async () => {
    answer()
    renderScreen(AdminScreen)
    expect(await screen.findByText('ESPN sync')).toBeTruthy()
    expect(screen.getByText('1 of 4 down')).toBeTruthy()
  })

  it('is view only: nothing on it but More and an error’s details', async () => {
    answer()
    server.getAccounts
      .mockResolvedValueOnce({
        today: '2026-12-28',
        accounts: [account()],
        next: 7,
      })
      .mockResolvedValueOnce({
        today: '2026-12-28',
        accounts: [account({ name: 'Priya Nair', email: 'priya@example.com' })],
        next: null,
      })
    renderScreen(AdminScreen)
    await screen.findByText('ESPN sync')
    const more = await screen.findByRole('button')
    expect(more.textContent).toBe('More')
    fireEvent.click(more)
    expect(await screen.findByText('Priya Nair')).toBeTruthy()
    expect(server.getAccounts).toHaveBeenLastCalledWith({ data: { before: 7 } })
    expect(screen.queryByRole('button')).toBeNull()
  })

  it('offers a failed part again, and keeps the rest', async () => {
    answer()
    server.getAccounts.mockRejectedValueOnce(new Error('D1 timed out'))
    renderScreen(AdminScreen)
    expect(await screen.findByText('Couldn’t load accounts.')).toBeTruthy()
    expect(screen.queryByText(/D1 timed out/)).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText('Sam Rivera')).toBeTruthy()
  })
})

describe('/admin', () => {
  const open = () =>
    (
      Route.options as unknown as {
        beforeLoad: (o: unknown) => Promise<void>
      }
    ).beforeLoad({ context: { queryClient: new QueryClient() } })

  it('is not found unless the server answers', async () => {
    server.getUsageTotals.mockRejectedValue(notFound())
    const error = await open().catch((e: unknown) => e)
    expect(isNotFound(error)).toBe(true)
    // Left to the root, as any unknown address is.
    expect(Route.options).not.toHaveProperty('notFoundComponent')
  })

  it('opens for whom it does', async () => {
    answer()
    await expect(open()).resolves.toBeUndefined()
  })
})
