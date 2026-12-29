// @vitest-environment happy-dom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { FakeSocket } from '../../helpers/fakeSocket'
import type { InfiniteData } from '@tanstack/react-query'
import type { GameDetail } from '@/lib/games/server'
import type { TimelinePage } from '@/lib/timeline/server'
import type { Follow, GameSummary, TimelineItem } from '@/lib/model/timeline'
import { followsToParam } from '@/lib/model/timeline'
import { gameKey } from '@/lib/games/queries'
import { gamesKey, timelineKey } from '@/lib/timeline/queries'
import { getOutlook } from '@/lib/outlook/server'
import { OUTLOOK_EVERY_MS, useOutlook } from '@/lib/outlook/queries'
import { getTimeline, getTimelineChanges } from '@/lib/timeline/server'
import {
  applyLiveEvents,
  useLiveTimeline,
} from '@/lib/timeline/useLiveTimeline'
import { applyStakes, untagged } from '@/lib/timeline/liveStakes'

/** The cursor pages are read at (undefined: a server without one). */
const server = vi.hoisted(() => ({ cursor: undefined as number | undefined }))
vi.mock('@/lib/timeline/server', () => ({
  getTimeline: vi.fn(({ data }: { data: { sportsDay: string } }) =>
    Promise.resolve({
      sportsDay: data.sportsDay,
      items: [],
      nextBefore: null,
      follows: 'league:mlb',
      scope: 'league:mlb',
      setup: null,
      ...(server.cursor === undefined ? {} : { cursor: server.cursor }),
    }),
  ),
  getGames: vi.fn(() => Promise.resolve([])),
  getTimelineChanges: vi.fn(),
  getTimelineStakes: vi.fn(),
}))
vi.mock('@/lib/outlook/server', () => ({
  getOutlook: vi.fn(() => Promise.resolve({ games: [] })),
}))
vi.mock('@/lib/games/server', () => ({
  getGameDetail: vi.fn(() => Promise.resolve(null)),
  getPlayDetail: vi.fn(() => Promise.resolve(null)),
}))

const DAY = '2026-10-01'
const MLB: Array<Follow> = [{ kind: 'league', league: 'mlb' }]
const MLB_SOURCE = { scope: 'mlb' as const, basis: '' }
const NHL: Array<Follow> = [{ kind: 'league', league: 'nhl' }]

function item(id: string, overrides: Partial<TimelineItem> = {}): TimelineItem {
  return {
    id,
    gameId: 'g1',
    league: 'mlb',
    sportsDay: DAY,
    kind: 'play',
    side: 'away',
    sequence: 1,
    occurredAt: '2026-10-01T23:00:00Z',
    segmentLabel: 'Top 1st',
    score: { away: 0, home: 0 },
    awayTeam: { id: 'a', abbreviation: 'PHI', logoUrl: null },
    homeTeam: { id: 'h', abbreviation: 'ATL', logoUrl: null },
    description: id,
    playType: 'single',
    significance: 'routine',
    milestone: null,
    status: 'active',
    revisedAt: null,
    overturnOf: null,
    headline: null,
    summary: null,
    players: [],
    detail: null,
    ...overrides,
  }
}

function game(id: string, overrides: Partial<GameSummary> = {}): GameSummary {
  return {
    id,
    league: 'mlb',
    sportsDay: DAY,
    status: 'live',
    startsAt: '2026-10-01T22:00:00Z',
    awayTeam: { id: 'a', abbreviation: 'PHI', name: 'Phillies', logoUrl: null },
    homeTeam: { id: 'h', abbreviation: 'ATL', name: 'Braves', logoUrl: null },
    score: { away: 0, home: 0 },
    situation: null,
    ...overrides,
  }
}

/** A cached page, read with these Follows (a Scope's, as resolved). */
const page = (
  items: Array<TimelineItem>,
  follows: string,
  extra: Partial<TimelinePage> = {},
) => ({
  pages: [
    {
      sportsDay: DAY,
      items,
      nextBefore: null,
      follows,
      scope: null,
      setup: null,
      cursor: 0,
      ...extra,
    },
  ],
  pageParams: [null],
})

type Pages = InfiniteData<TimelinePage, string | null>
const pageIds = (qc: QueryClient, follows: Array<Follow>) =>
  qc
    .getQueryData<Pages>(timelineKey(DAY, followsToParam(follows)))
    ?.pages.flatMap((p) => p.items.map((i) => i.id))

function client() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  })
}

describe('applyLiveEvents', () => {
  it('gives each cached Scope only the plays its Follows cover', () => {
    const qc = client()
    qc.setQueryData(
      timelineKey(DAY, followsToParam(MLB)),
      page([], followsToParam(MLB)),
    )
    qc.setQueryData(
      timelineKey(DAY, followsToParam(NHL)),
      page([], followsToParam(NHL)),
    )

    applyLiveEvents(qc, DAY, [
      { type: 'upsert', item: item('mlb-1') },
      { type: 'upsert', item: item('nhl-1', { league: 'nhl' }) },
    ])

    expect(pageIds(qc, MLB)).toEqual(['mlb-1'])
    expect(pageIds(qc, NHL)).toEqual(['nhl-1'])
  })

  it('gives a Scope read on the server the plays its resolved Follows cover', () => {
    const qc = client()
    // Keyed by the Scope (and what it depends on); the page says what the
    // server turned it into.
    const key = timelineKey(DAY, 'scope:following|[]')
    qc.setQueryData(key, page([], 'team:tm_phi,league:nhl'))

    applyLiveEvents(qc, DAY, [
      { type: 'upsert', item: item('mlb-1') },
      {
        type: 'upsert',
        item: item('phi-1', {
          awayTeam: { id: 'tm_phi', abbreviation: 'PHI', logoUrl: null },
        }),
      },
      { type: 'upsert', item: item('nhl-1', { league: 'nhl' }) },
    ])

    const ids = qc
      .getQueryData<Pages>(key)
      ?.pages.flatMap((p) => p.items.map((i) => i.id))
    expect(ids?.sort()).toEqual(['nhl-1', 'phi-1'])
  })

  it('keeps what the server said a play and a Game did for the Viewer', () => {
    const qc = client()
    const mine = {
      affectsMe: true,
      fantasy: { side: 'mine' as const, names: ['Harper'] },
      legs: [],
    }
    const key = timelineKey(DAY, followsToParam(MLB))
    qc.setQueryData(
      key,
      page([item('p1', { stakes: mine })], followsToParam(MLB)),
    )
    qc.setQueryData(gamesKey(DAY), [game('g1', { stakes: ['fantasy'] })])
    // A revision and a Game update off the socket carry no Viewer's Stakes.
    applyLiveEvents(qc, DAY, [
      { type: 'upsert', item: item('p1', { description: 'revised' }) },
      { type: 'game', game: game('g1', { status: 'final' }) },
    ])
    const held = qc.getQueryData<Pages>(key)?.pages[0].items[0]
    expect(held).toMatchObject({ description: 'revised', stakes: mine })
    expect(
      qc.getQueryData<Array<GameSummary>>(gamesKey(DAY))?.[0],
    ).toMatchObject({ status: 'final', stakes: ['fantasy'] })
  })

  it('asks for the Stakes of new plays naming a Player, and puts them in', () => {
    const qc = client()
    const key = timelineKey(DAY, followsToParam(MLB))
    qc.setQueryData(
      key,
      page([item('p1', { stakes: null })], followsToParam(MLB), {
        hasStakes: true,
      }),
    )
    const harper = [{ id: 'pl_harper', name: 'Bryce Harper', role: 'batter' }]
    const events = [
      { type: 'upsert' as const, item: item('p2', { players: harper }) },
      { type: 'upsert' as const, item: item('p3') }, // names no one
      {
        type: 'upsert' as const,
        item: item('nhl', { league: 'nhl', players: harper }),
      },
    ]
    applyLiveEvents(qc, DAY, events)
    // Not p3 (no Player), not the NHL play (no cached page took it).
    expect(untagged(qc, DAY, events)).toEqual(['p2'])
    const stakes = { affectsMe: true, fantasy: null, legs: [] }
    applyStakes(qc, DAY, {
      hasStakes: true,
      items: [{ id: 'p2', stakes }],
    })
    expect(
      qc.getQueryData<Pages>(key)?.pages[0].items.find((i) => i.id === 'p2')
        ?.stakes,
    ).toEqual(stakes)
    expect(untagged(qc, DAY, events)).toEqual([])
  })

  it('asks nothing while the Viewer has no Stakes', () => {
    const qc = client()
    qc.setQueryData(
      timelineKey(DAY, followsToParam(MLB)),
      page([], followsToParam(MLB), { hasStakes: false }),
    )
    const events = [
      {
        type: 'upsert' as const,
        item: item('p2', {
          players: [{ id: 'pl_x', name: 'X', role: 'batter' }],
        }),
      },
    ]
    applyLiveEvents(qc, DAY, events)
    expect(untagged(qc, DAY, events)).toEqual([])
  })

  it('removes a play from every Scope', () => {
    const qc = client()
    qc.setQueryData(
      timelineKey(DAY, followsToParam(MLB)),
      page([item('p1')], followsToParam(MLB)),
    )
    applyLiveEvents(qc, DAY, [{ type: 'remove', id: 'p1', gameId: 'g1' }])
    expect(pageIds(qc, MLB)).toEqual([])
  })

  it("keeps the day's Games current, and only that day's", () => {
    const qc = client()
    qc.setQueryData(gamesKey(DAY), [game('g1', { status: 'scheduled' })])

    applyLiveEvents(qc, DAY, [
      { type: 'game', game: game('g1') },
      { type: 'game', game: game('g2') },
      { type: 'game', game: game('g3', { sportsDay: '2026-10-02' }) },
    ])

    const games = qc.getQueryData<Array<GameSummary>>(gamesKey(DAY))
    expect(games?.map((g) => [g.id, g.status])).toEqual([
      ['g1', 'live'],
      ['g2', 'live'],
    ])
  })

  it('hands an open Game its own plays and Situation', () => {
    const qc = client()
    const detail: GameDetail = {
      game: game('g1', { status: 'scheduled' }),
      box: null,
      items: [item('p1', { sequence: 1 })],
    }
    qc.setQueryData(gameKey('g1'), detail)

    applyLiveEvents(qc, DAY, [
      { type: 'upsert', item: item('p2', { sequence: 2 }) },
      { type: 'upsert', item: item('other', { gameId: 'g9' }) },
      { type: 'game', game: game('g1') },
    ])

    const next = qc.getQueryData<GameDetail>(gameKey('g1'))
    expect(next?.items.map((i) => i.id)).toEqual(['p1', 'p2'])
    expect(next?.game.status).toBe('live')
    // A Game nobody opened isn't cached on the socket's account.
    expect(qc.getQueryData(gameKey('g9'))).toBeUndefined()
  })
})

describe('useLiveTimeline', () => {
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    FakeSocket.reset()
    vi.stubGlobal('WebSocket', FakeSocket)
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
    server.cursor = undefined
    vi.mocked(getTimelineChanges).mockReset()
  })

  function render(qc: QueryClient, sportsDay: string, today: string) {
    return renderHook(() => useLiveTimeline(MLB_SOURCE, sportsDay, today), {
      wrapper: ({ children }) => (
        <QueryClientProvider client={qc}>{children}</QueryClientProvider>
      ),
    })
  }

  it('reads the Outlook again when a Game with a stake moves, a burst at a time', async () => {
    const qc = client()
    const { result } = render(qc, DAY, DAY)
    await waitFor(() => expect(result.current.loading).toBe(false))
    act(() => FakeSocket.latest.open())
    qc.setQueryData(gamesKey(DAY), [
      game('g1', { stakes: ['prediction'] }),
      game('g2', { stakes: ['following'] }),
    ])
    renderHook(() => useOutlook('all', { enabled: true, basis: 0 }), {
      wrapper: ({ children }) => (
        <QueryClientProvider client={qc}>{children}</QueryClientProvider>
      ),
    })
    const reads = vi.mocked(getOutlook)
    await waitFor(() => expect(reads).toHaveBeenCalled())
    reads.mockClear()
    const say = (event: object) =>
      act(() => FakeSocket.latest.message([event as never]))

    say({ type: 'game', game: game('g2', { score: { away: 1, home: 0 } }) })
    await act(() => vi.advanceTimersByTimeAsync(OUTLOOK_EVERY_MS + 50))
    expect(reads).not.toHaveBeenCalled()

    for (const away of [1, 2, 3])
      say({ type: 'game', game: game('g1', { score: { away, home: 0 } }) })
    expect(reads).not.toHaveBeenCalled()
    await act(() => vi.advanceTimersByTimeAsync(OUTLOOK_EVERY_MS + 50))
    expect(reads).toHaveBeenCalledTimes(1)
    // Nothing moved since: nothing asked.
    await act(() => vi.advanceTimersByTimeAsync(60_000))
    expect(reads).toHaveBeenCalledTimes(1)
  })

  it("routes today's socket events into the cache", async () => {
    const qc = client()
    const { result } = render(qc, DAY, DAY)
    await waitFor(() => expect(result.current.loading).toBe(false))
    expect(FakeSocket.all).toHaveLength(1)

    act(() => FakeSocket.latest.open())
    act(() => FakeSocket.latest.message([{ type: 'upsert', item: item('p1') }]))

    await waitFor(() =>
      expect(result.current.items.map((i) => i.id)).toEqual(['p1']),
    )
    expect(result.current.connection).toBe('live')
  })

  it('opens no socket for a past day', async () => {
    const qc = client()
    const { result } = render(qc, '2026-09-30', DAY)
    await waitFor(() => expect(result.current.loading).toBe(false))
    expect(FakeSocket.all).toHaveLength(0)
  })

  it("refetches the day's pages, Games and open Games after a reconnect", async () => {
    const qc = client()
    qc.setQueryData(gameKey('g1'), null)
    const { result } = render(qc, DAY, DAY)
    await waitFor(() => expect(result.current.loading).toBe(false))
    act(() => FakeSocket.latest.open())

    const invalidate = vi.spyOn(qc, 'invalidateQueries')
    act(() => FakeSocket.latest.drop())
    act(() => {
      window.dispatchEvent(new Event('online'))
    })
    act(() => FakeSocket.latest.open())

    const keys = invalidate.mock.calls.map(([filters]) => filters?.queryKey)
    expect(keys).toEqual(
      expect.arrayContaining([['timeline', DAY], gamesKey(DAY), ['game']]),
    )
  })

  describe('catch-up (docs/adr/0013)', () => {
    const changesAnswer = (
      changes: Array<unknown>,
      cursor: number,
      extra: Record<string, unknown> = {},
    ) => ({ changes, cursor, more: false, reset: false, ...extra })

    it('fills the gap between reading the page and connecting', async () => {
      server.cursor = 10
      vi.mocked(getTimelineChanges).mockResolvedValue(
        changesAnswer(
          [{ type: 'upsert', seq: 11, item: item('missed') }],
          11,
        ) as never,
      )
      const qc = client()
      const { result } = render(qc, DAY, DAY)
      await waitFor(() => expect(result.current.loading).toBe(false))
      act(() => FakeSocket.latest.open())

      await waitFor(() =>
        expect(result.current.items.map((i) => i.id)).toEqual(['missed']),
      )
      expect(getTimelineChanges).toHaveBeenCalledWith({
        data: { since: 10, sportsDay: DAY },
      })
    })

    it('asks for what it missed since the last cursor, instead of reading the day again', async () => {
      server.cursor = 10
      vi.mocked(getTimelineChanges).mockResolvedValue(
        changesAnswer([], 10) as never,
      )
      const qc = client()
      const { result } = render(qc, DAY, DAY)
      await waitFor(() => expect(result.current.loading).toBe(false))
      act(() => FakeSocket.latest.open())
      act(() =>
        FakeSocket.latest.message([
          { type: 'upsert', seq: 14, item: item('p1') },
          { type: 'remove', seq: 15, id: 'gone', gameId: 'g1' },
        ]),
      )
      vi.mocked(getTimelineChanges).mockClear()
      vi.mocked(getTimelineChanges).mockResolvedValue(
        changesAnswer(
          [
            { type: 'upsert', seq: 16, item: item('p2', { sequence: 2 }) },
            { type: 'remove', seq: 17, id: 'p1', gameId: 'g1' },
          ],
          17,
        ) as never,
      )
      const reads = vi.mocked(getTimeline).mock.calls.length
      act(() => FakeSocket.latest.drop())
      act(() => {
        window.dispatchEvent(new Event('online'))
      })
      act(() => FakeSocket.latest.open())

      await waitFor(() =>
        expect(result.current.items.map((i) => i.id)).toEqual(['p2']),
      )
      expect(getTimelineChanges).toHaveBeenCalledWith({
        data: { since: 15, sportsDay: DAY },
      })
      expect(vi.mocked(getTimeline).mock.calls.length).toBe(reads)
    })

    it('reads the day again when the gap is past the change log', async () => {
      server.cursor = 10
      vi.mocked(getTimelineChanges).mockResolvedValue(
        changesAnswer([], 10, { reset: true }) as never,
      )
      const qc = client()
      const { result } = render(qc, DAY, DAY)
      await waitFor(() => expect(result.current.loading).toBe(false))
      const invalidate = vi.spyOn(qc, 'invalidateQueries')
      act(() => FakeSocket.latest.open())
      await waitFor(() =>
        expect(
          invalidate.mock.calls.map(([filters]) => filters?.queryKey),
        ).toEqual(expect.arrayContaining([['timeline', DAY], gamesKey(DAY)])),
      )
    })
  })
})
