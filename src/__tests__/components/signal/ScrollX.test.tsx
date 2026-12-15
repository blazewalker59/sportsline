// @vitest-environment happy-dom
/**
 * Wide box scores: the Player column pinned, and an edge fade and a key
 * saying more columns are there, only while there are.
 */

import { act, cleanup, fireEvent, render } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import basketball from '../../fixtures/fantasy/basketball-category-matchup.json'
import type { MatchupView, WireLeague } from '@/lib/fantasy/matchup'
import type { GameSummary } from '@/lib/model/timeline'
import type { GameBox } from '@/lib/model/types'
import { ScrollX } from '@/components/signal/ScrollX'
import { BoxScore } from '@/components/games/BoxScore'
import { CategoryLineup } from '@/components/fantasy/CategoryLineup'
import { readMatchup } from '@/lib/fantasy/matchup'

afterEach(cleanup)

/** Gives the scroller a size happy-dom doesn't lay out, and scrolls it. */
function size(
  scroller: HTMLElement,
  {
    client,
    scroll,
    left = 0,
  }: { client: number; scroll: number; left?: number },
) {
  Object.defineProperty(scroller, 'clientWidth', {
    configurable: true,
    value: client,
  })
  Object.defineProperty(scroller, 'scrollWidth', {
    configurable: true,
    value: scroll,
  })
  scroller.scrollLeft = left
  act(() => {
    fireEvent.scroll(scroller)
  })
}

const fade = (side: 'left' | 'right') =>
  document.querySelector<HTMLElement>(`[data-fade="${side}"]`)!

describe('ScrollX', () => {
  it('shows nothing while everything fits', () => {
    const { getByRole, queryByLabelText } = render(
      <ScrollX label="Stats">
        <table />
      </ScrollX>,
    )
    size(getByRole('region', { name: 'Stats' }), { client: 400, scroll: 400 })
    expect(fade('left').className).toContain('opacity-0')
    expect(fade('right').className).toContain('opacity-0')
    expect(queryByLabelText('More columns')).toBeNull()
  })

  it('fades the edge with more, and a key steps a page over', () => {
    const { getByRole, getByLabelText, queryByLabelText } = render(
      <ScrollX label="Stats">
        <table />
      </ScrollX>,
    )
    const scroller = getByRole('region', { name: 'Stats' })
    // Keyboard users scroll it with the arrows.
    expect(scroller.tabIndex).toBe(0)
    size(scroller, { client: 328, scroll: 548 })
    expect(fade('right').className).toContain('opacity-100')
    expect(fade('left').className).toContain('opacity-0')
    const scrollBy = vi.fn()
    scroller.scrollBy = scrollBy as never
    fireEvent.click(getByLabelText('More columns'))
    expect(scrollBy).toHaveBeenCalledWith(
      expect.objectContaining({ behavior: 'smooth' }),
    )
    // Midway: both edges.
    size(scroller, { client: 328, scroll: 548, left: 100 })
    expect(fade('left').className).toContain('opacity-100')
    expect(fade('right').className).toContain('opacity-100')
    // At the end: only the left, and the key goes.
    size(scroller, { client: 328, scroll: 548, left: 220 })
    expect(fade('right').className).toContain('opacity-0')
    expect(queryByLabelText('More columns')).toBeNull()
  })
})

describe('the Fantasy category box score', () => {
  const m = readMatchup(
    'basketball',
    basketball as unknown as WireLeague,
    1,
  )! as MatchupView

  it('pins the Player column, reaches every category, and marks overflow', () => {
    const { getByRole } = render(
      <CategoryLineup
        sport="basketball"
        categories={m.categories!}
        mine={m.mine}
        opponent={m.opponent}
        lineups={{ mine: m.mine.lineup, theirs: m.opponent!.lineup }}
        games={[]}
        knowsGames={false}
      />,
    )
    const scroller = getByRole('region', { name: /box score$/ })
    const sticky = scroller.querySelectorAll('th.sticky')
    // The header, every Player and the totals.
    expect(sticky.length).toBeGreaterThan(m.mine.lineup.length)
    for (const th of sticky) expect(th.className).toContain('left-0')
    const headers = [...scroller.querySelectorAll('thead th')].map(
      (th) => th.textContent,
    )
    // Minutes precede the scoring categories (shooting as makes/attempts).
    expect(headers[1]).toBe('MIN')
    expect(m.categories).toHaveLength(9)
    expect(headers.slice(2)).toEqual(
      m.categories!.map((c) => c.label.replace(/%$/, '')),
    )
    // About 548px of columns in a phone's 328.
    size(scroller, { client: 328, scroll: 548 })
    expect(fade('right').className).toContain('opacity-100')
  })
})

describe('the game box score', () => {
  const game = {
    awayTeam: { id: 'kc', abbreviation: 'KC', logoUrl: null },
    homeTeam: { id: 'lv', abbreviation: 'LV', logoUrl: null },
  } as GameSummary
  const box: GameBox = {
    linescore: {
      segments: [],
      away: [],
      home: [],
      totalColumns: [],
      awayTotals: [],
      homeTotals: [],
    },
    tables: [
      {
        side: 'away',
        title: 'KC Passing',
        columns: ['C/ATT', 'YDS', 'AVG', 'TD', 'INT', 'SACKS', 'QBR', 'RTG'],
        rows: [
          {
            player: { id: null, name: 'Patrick Mahomes' },
            note: null,
            sub: false,
            values: ['24/33', 291, 8.8, 2, 0, '1-7', 71.2, 112.4],
          },
        ],
      },
    ],
  }

  it('pins the Player column while the stats scroll', () => {
    const { getByRole } = render(<BoxScore box={box} game={game} />)
    const scroller = getByRole('region', { name: 'Passing box score' })
    const name = scroller.querySelector('tbody th')!
    expect(name.className).toContain('sticky')
    expect(name.className).toContain('left-0')
    expect(name.className).toContain('bg-surface')
    expect(name.textContent).toBe('Patrick Mahomes')
    expect(
      scroller.querySelector('thead th')!.hasAttribute('data-sticky-col'),
    ).toBe(true)
    expect(scroller.querySelectorAll('thead th')).toHaveLength(9)
    size(scroller, { client: 328, scroll: 600 })
    expect(fade('right').className).toContain('opacity-100')
  })
})
