// @vitest-environment happy-dom
/**
 * The desktop keyboard: the ⌘K palette, the ? help generated from the
 * keymap, J/K through a list, commands that click their buttons (C opens
 * Cash out's sheet, never confirms), keys never firing while typing or
 * under a sheet, hints, and the keyboard going back where it was.
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import {
  Outlet,
  RouterProvider,
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
} from '@tanstack/react-router'
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useState } from 'react'
import type { PaletteItem } from '@/components/keys/Keyboard'
import {
  HINTS_KEY,
  KeyHint,
  KeyboardProvider,
  useCommand,
  useFocusReturn,
  usePaletteItems,
} from '@/components/keys/Keyboard'
import { rankItems } from '@/components/keys/Palette'
import { helpGroups } from '@/components/keys/ShortcutsHelp'
import { isMac } from '@/lib/keys/keymap'

const mod = () => (isMac() ? { metaKey: true } : { ctrlKey: true })
const press = (key: string, init: Record<string, unknown> = {}) =>
  fireEvent.keyDown(document.activeElement ?? window, { key, ...init })

function mount(screenContent: React.ReactNode, url = '/') {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  })
  const rootRoute = createRootRoute({
    component: () => (
      <KeyboardProvider>
        <Outlet />
      </KeyboardProvider>
    ),
  })
  const page = (path: string, content: React.ReactNode) =>
    createRoute({
      getParentRoute: () => rootRoute,
      path,
      component: () => <>{content}</>,
    })
  const router = createRouter({
    routeTree: rootRoute.addChildren([
      page('/', screenContent),
      page('/predictions', <p>Predictions screen</p>),
      page('/fantasy', <p>Fantasy screen</p>),
      page('/follows', <p>Follows screen</p>),
    ]),
    history: createMemoryHistory({ initialEntries: [url] }),
  })
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  )
  return { router }
}

beforeEach(() => localStorage.clear())
afterEach(() => {
  cleanup()
  vi.useRealTimers()
})

function Items({ items }: { items: Array<PaletteItem> }) {
  usePaletteItems('test', items)
  return (
    <button type="button" data-testid="opener">
      Opener
    </button>
  )
}

describe('the ⌘K palette', () => {
  it('opens on ⌘K, finds what’s loaded, runs it, and gives the keyboard back', async () => {
    const picked = vi.fn()
    mount(
      <Items
        items={[
          {
            id: 'game:1',
            group: 'Games',
            label: 'PHI @ ATL',
            hint: 'MLB · 2–3 Top 5th',
            keywords: 'Philadelphia Phillies Atlanta Braves',
            run: picked,
          },
          {
            id: 'prediction:1',
            group: 'Predictions',
            label: 'Joe Burrow: 2+ passing touchdowns',
            run: () => {},
          },
        ]}
      />,
    )
    const opener = await screen.findByTestId('opener')
    opener.focus()
    press('k', mod())
    const dialog = await screen.findByRole('dialog', {
      name: 'Command palette',
    })
    const box = within(dialog).getByRole('combobox')
    expect(document.activeElement).toBe(box)
    // Screens and commands are there before typing, with their keys.
    expect(
      within(dialog).getByRole('option', { name: /Predictions/ }),
    ).toBeTruthy()
    expect(
      within(dialog).getByRole('option', { name: /Keyboard shortcuts/ }),
    ).toBeTruthy()
    fireEvent.change(box, { target: { value: 'braves' } })
    const options = within(dialog).getAllByRole('option')
    expect(options[0].textContent).toContain('PHI @ ATL')
    expect(options[0].getAttribute('aria-selected')).toBe('true')
    expect(box.getAttribute('aria-activedescendant')).toBe(options[0].id)
    fireEvent.keyDown(box, { key: 'Enter' })
    expect(picked).toHaveBeenCalledOnce()
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(document.activeElement).toBe(opener)
  })

  it('↑ ↓ choose, Esc closes, a screen row navigates', async () => {
    const { router } = mount(<Items items={[]} />)
    await screen.findByTestId('opener')
    press('k', mod())
    const dialog = await screen.findByRole('dialog')
    const box = within(dialog).getByRole('combobox')
    fireEvent.change(box, { target: { value: 'fantasy' } })
    fireEvent.keyDown(box, { key: 'ArrowDown' })
    fireEvent.keyDown(box, { key: 'ArrowUp' })
    fireEvent.keyDown(box, { key: 'Enter' })
    await waitFor(() => expect(router.state.location.pathname).toBe('/fantasy'))
    press('k', mod())
    const again = await screen.findByRole('dialog')
    fireEvent.keyDown(within(again).getByRole('combobox'), { key: 'Escape' })
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('ranks whole words and starts first', () => {
    const items = [
      { group: 'Teams', label: 'New York Knicks' },
      { group: 'Teams', label: 'Kansas City Chiefs' },
      { group: 'Players', label: 'Patrick Mahomes', keywords: 'KC chiefs' },
    ]
    expect(rankItems(items, 'chiefs').map((i) => i.label)).toEqual([
      'Kansas City Chiefs',
      'Patrick Mahomes',
    ])
    expect(rankItems(items, 'k').map((i) => i.label)).toEqual([
      'Kansas City Chiefs',
      'New York Knicks',
      'Patrick Mahomes',
    ])
  })
})

describe('the shortcuts help', () => {
  it('lists every shortcut from the keymap, the screen you’re on first', () => {
    const groups = helpGroups('/')
    expect(groups[0].title).toBe('Timeline')
    const all = groups.flatMap((g) => g.rows.map((r) => r.name))
    for (const name of [
      'Command palette',
      'Next item',
      'Show everything',
      'Highlights on or off',
      'Cash out…',
      'Go to Predictions',
    ])
      expect(all).toContain(name)
    expect(helpGroups('/predictions')[0].title).toBe('Predictions')
    expect(helpGroups('/', 'cash').flatMap((g) => g.rows)).toHaveLength(1)
  })

  it('opens on ?, filters, and Esc gives the keyboard back', async () => {
    mount(<Items items={[]} />)
    const opener = await screen.findByTestId('opener')
    opener.focus()
    press('?', { shiftKey: true })
    const sheet = await screen.findByRole('dialog', {
      name: 'Keyboard shortcuts',
    })
    expect(within(sheet).getByText('Command palette')).toBeTruthy()
    expect(
      within(sheet).queryAllByText(isMac() ? '⌘K' : 'Ctrl+K'),
    ).toHaveLength(1)
    const filter = within(sheet).getByRole('searchbox', {
      name: 'Filter shortcuts',
    })
    fireEvent.change(filter, { target: { value: 'highlights' } })
    expect(within(sheet).getByText('Highlights on or off')).toBeTruthy()
    expect(within(sheet).queryByText('Command palette')).toBeNull()
    fireEvent.keyDown(window, { key: 'Escape' })
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull(), {
      timeout: 1000,
    })
    // Focus comes back once the sheet's exit lets go of the page (inert).
    await waitFor(() => expect(document.activeElement).toBe(opener), {
      timeout: 1000,
    })
  })

  it('opens on ⌘/ too', async () => {
    mount(<Items items={[]} />)
    await screen.findByTestId('opener')
    press('/', mod())
    expect(
      await screen.findByRole('dialog', { name: 'Keyboard shortcuts' }),
    ).toBeTruthy()
  })
})

function List() {
  return (
    <>
      <input aria-label="Search" />
      <ol>
        {['one', 'two', 'three'].map((n) => (
          <li key={n}>
            <a href={`#${n}`} data-nav-item="" data-team-id={`tm_${n}`}>
              Play {n}
            </a>
          </li>
        ))}
      </ol>
    </>
  )
}

describe('J/K through a list', () => {
  it('J and K move; the arrows only once an item has the keyboard', async () => {
    mount(<List />)
    const items = await screen.findAllByRole('link')
    press('j')
    expect(document.activeElement).toBe(items[0])
    press('j')
    expect(document.activeElement).toBe(items[1])
    press('ArrowDown')
    expect(document.activeElement).toBe(items[2])
    press('k')
    expect(document.activeElement).toBe(items[1])
    press('ArrowUp')
    expect(document.activeElement).toBe(items[0])
    // Off the list the arrows are the page's (it scrolls).
    ;(document.activeElement as HTMLElement).blur()
    const arrow = fireEvent.keyDown(document.body, { key: 'ArrowDown' })
    expect(arrow).toBe(true) // not prevented
    expect(document.activeElement).toBe(document.body)
  })

  it('never while typing', async () => {
    mount(<List />)
    const search = await screen.findByRole('textbox', { name: 'Search' })
    search.focus()
    press('j')
    expect(document.activeElement).toBe(search)
    // Nor do the screen keys: typing "2" stays in the box.
    press('2')
    expect(document.activeElement).toBe(search)
  })
})

function Buttons({
  onCash,
  onHighlights,
}: {
  onCash: () => void
  onHighlights: () => void
}) {
  const [cashing, setCashing] = useState(false)
  return (
    <>
      <button
        type="button"
        data-command="prediction.cash-out"
        className="relative"
        onClick={() => {
          onCash()
          setCashing(true)
        }}
      >
        Cash out
        <KeyHint command="prediction.cash-out" />
      </button>
      <button
        type="button"
        data-command="timeline.highlights"
        onClick={onHighlights}
      >
        Highlights
      </button>
      {cashing && (
        <div role="dialog" aria-label="Cash out">
          <button type="button">Hold to cash out</button>
        </div>
      )}
    </>
  )
}

describe('commands that are buttons', () => {
  it('C opens the cash-out sheet as a click would; nothing else runs under it', async () => {
    const onCash = vi.fn()
    const onHighlights = vi.fn()
    mount(<Buttons onCash={onCash} onHighlights={onHighlights} />)
    await screen.findByText('Highlights')
    press('h')
    expect(onHighlights).toHaveBeenCalledOnce()
    press('c')
    expect(onCash).toHaveBeenCalledOnce()
    // The sheet has the keyboard: C again (or H) does nothing, and its
    // hold-to-confirm key is only the sheet's to press.
    expect(screen.getByRole('dialog', { name: 'Cash out' })).toBeTruthy()
    press('c')
    press('h')
    expect(onCash).toHaveBeenCalledOnce()
    expect(onHighlights).toHaveBeenCalledOnce()
  })

  it('shows keycaps on buttons with the setting, or while ⌘/Ctrl is held', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    mount(<Buttons onCash={() => {}} onHighlights={() => {}} />)
    await screen.findByText('Highlights')
    const hint = document.querySelector(
      '[data-key-hint="prediction.cash-out"]',
    )!
    expect(hint.textContent).toBe('C')
    expect(hint.getAttribute('aria-hidden')).toBe('true')
    const root = document.documentElement
    expect(root.hasAttribute('data-key-hints')).toBe(false)
    // Holding the modifier peeks.
    fireEvent.keyDown(window, { key: isMac() ? 'Meta' : 'Control' })
    act(() => {
      vi.advanceTimersByTime(500)
    })
    expect(root.hasAttribute('data-key-hints')).toBe(true)
    fireEvent.keyUp(window, { key: isMac() ? 'Meta' : 'Control' })
    expect(root.hasAttribute('data-key-hints')).toBe(false)
    // The setting keeps them on.
    act(() => {
      localStorage.setItem(HINTS_KEY, '1')
      window.dispatchEvent(new Event('sportsline:device-value'))
    })
    expect(root.hasAttribute('data-key-hints')).toBe(true)
  })
})

function Shadowing({
  run,
}: {
  run: (e: KeyboardEvent | null) => boolean | void
}) {
  useCommand('timeline.highlights', run)
  return (
    <button
      type="button"
      data-command="timeline.highlights"
      onClick={() => run(null)}
    >
      H
    </button>
  )
}

describe('a screen’s own handler', () => {
  it('shadows the built-in until it declines', async () => {
    const run = vi.fn<(e: KeyboardEvent | null) => boolean | void>(() => true)
    mount(<Shadowing run={run} />)
    await screen.findByText('H')
    press('h')
    expect(run).toHaveBeenCalledTimes(1)
    expect(run.mock.calls[0][0]?.key).toBe('h')
    // Declined: the built-in clicks the button (which calls run again).
    run.mockReturnValueOnce(false)
    press('h')
    expect(run).toHaveBeenCalledTimes(3)
  })
})

function PaneHarness() {
  const [open, setOpen] = useState(false)
  useFocusReturn(open)
  return (
    <>
      <button type="button" onClick={() => setOpen(true)}>
        Card
      </button>
      {open && (
        <aside>
          <button type="button" onClick={() => setOpen(false)}>
            Close pane
          </button>
        </aside>
      )}
    </>
  )
}

describe('focus return', () => {
  it('closing a pane hands the keyboard back to what opened it', async () => {
    mount(<PaneHarness />)
    const card = await screen.findByText('Card')
    card.focus()
    fireEvent.click(card)
    const close = screen.getByText('Close pane')
    close.focus()
    fireEvent.click(close)
    expect(screen.queryByText('Close pane')).toBeNull()
    expect(document.activeElement).toBe(card)
  })
})
