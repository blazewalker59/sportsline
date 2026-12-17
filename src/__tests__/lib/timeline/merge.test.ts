import { describe, expect, it } from 'vitest'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/vitest'
import type { Gen } from '@anomaly/tear/pbt'
import type {
  GameSummary,
  TimelineEvent,
  TimelineItem,
} from '@/lib/model/timeline'
import type { TimelineState } from '@/lib/timeline/merge'
import {
  applyEvents,
  applyEventsToPages,
  emptyState,
  keepStakes,
  orderedGames,
  orderedItems,
  readMarkerIndex,
} from '@/lib/timeline/merge'

const DAY = '2026-10-01'

function item(
  id: string,
  occurredAt: string,
  sequence = 0,
  overrides: Partial<TimelineItem> = {},
): TimelineItem {
  return {
    id,
    gameId: 'g1',
    league: 'mlb',
    sportsDay: DAY,
    kind: 'play',
    side: 'away',
    sequence,
    occurredAt,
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

function game(id: string, status: string, startsAt: string): GameSummary {
  return {
    id,
    league: 'mlb',
    sportsDay: DAY,
    status,
    startsAt,
    awayTeam: { id: 'a', abbreviation: 'PHI', name: 'Phillies', logoUrl: null },
    homeTeam: { id: 'h', abbreviation: 'ATL', name: 'Braves', logoUrl: null },
    score: { away: 0, home: 0 },
    situation: null,
  }
}

// Live events as a rule: upserts, removes and Games over five ids, with
// times and sequences from tiny pools so ties are common, and the odd item
// from another Sports Day.
const IDS = ['a', 'b', 'c', 'd', 'e'] as const
const genId = gen.constantFrom(...IDS)
const genEvent: Gen<TimelineEvent> = gen.oneOf(
  gen
    .record({
      id: genId,
      minute: gen.int({ min: 0, max: 2 }),
      sequence: gen.int({ min: 0, max: 2 }),
      description: gen.constantFrom('Single', 'E6'),
      otherDay: gen.int({ min: 0, max: 5 }),
    })
    .map(({ id, minute, sequence, description, otherDay }) => ({
      type: 'upsert' as const,
      item: item(id, `2026-10-01T23:0${minute}:00Z`, sequence, {
        description,
        ...(otherDay === 0 ? { sportsDay: '2026-09-30' } : {}),
      }),
    })),
  genId.map((id) => ({ type: 'remove' as const, id, gameId: 'g1' })),
  gen
    .record({ id: genId, status: gen.constantFrom('live', 'final') })
    .map(({ id, status }) => ({
      type: 'game' as const,
      game: game(id, status, '2026-10-01T23:00:00Z'),
    })),
)
const genEvents = gen.array(genEvent, { maxLength: 8 })

/** The state's contents by id (orderedItems' order is its own property). */
const view = (s: TimelineState) => ({
  sportsDay: s.sportsDay,
  items: [...s.items].sort(([a], [b]) => a.localeCompare(b)),
  games: [...s.games].sort(([a], [b]) => a.localeCompare(b)),
})

describe('Timeline merge', () => {
  propTest(
    'applying events twice is the same as once',
    property(genEvents, (events, cx) => {
      cx.collect(`${events.length} events`)
      const once = applyEvents(emptyState(DAY), events)
      expect(view(applyEvents(once, events)), 'idempotent').toEqual(view(once))
    }),
  )

  propTest(
    'splitting the events anywhere gives the same state',
    property(genEvents, gen.int({ min: 0, max: 8 }), (events, at, cx) => {
      const cut = Math.min(at, events.length)
      cx.collect(cut === 0 || cut === events.length ? 'edge' : 'middle')
      const whole = applyEvents(emptyState(DAY), events)
      const split = applyEvents(
        applyEvents(emptyState(DAY), events.slice(0, cut)),
        events.slice(cut),
      )
      expect(view(split), 'split').toEqual(view(whole))
    }),
  )

  propTest(
    'orderedItems is newest first, in-Game order on ties, one per id, the day only',
    property(genEvents, (events, cx) => {
      const items = orderedItems(applyEvents(emptyState(DAY), events))
      cx.collect(`${items.length} items`)
      const ids = items.map((i) => i.id)
      expect(new Set(ids).size, 'unique ids').toBe(ids.length)
      for (const i of items) expect(i.sportsDay, 'same Sports Day').toBe(DAY)
      for (let k = 1; k < items.length; k++) {
        const [a, b] = [items[k - 1], items[k]]
        const ordered =
          a.occurredAt > b.occurredAt ||
          (a.occurredAt === b.occurredAt && a.sequence >= b.sequence)
        expect(ordered, 'newest first, then in-Game order').toBe(true)
      }
      // Every id whose last event that day is an upsert is there, as sent.
      const last = new Map<string, TimelineItem | null>()
      for (const e of events) {
        if (e.type === 'upsert' && e.item.sportsDay === DAY)
          last.set(e.item.id, e.item)
        if (e.type === 'remove') last.set(e.id, null)
      }
      const want = [...last.values()].filter((i): i is TimelineItem => !!i)
      expect(
        [...items].sort((x, y) => x.id.localeCompare(y.id)),
        'latest upserts, nothing removed',
      ).toEqual(want.sort((x, y) => x.id.localeCompare(y.id)))
    }),
  )

  propTest(
    'a remove for an id never upserted is a no-op',
    property(genEvents, genId, (events, id, cx) => {
      const kept = events.filter(
        (e) =>
          !(e.type === 'upsert' && e.item.id === id) &&
          !(e.type === 'remove' && e.id === id),
      )
      cx.collect(kept.length === events.length ? 'untouched' : 'filtered')
      const s = applyEvents(emptyState(DAY), kept)
      const after = applyEvents(s, [{ type: 'remove', id, gameId: 'g1' }])
      expect(after, 'same state object').toBe(s)
    }),
  )

  it('lists live Games first, then upcoming, then finished', () => {
    const s = applyEvents(emptyState(DAY), [
      { type: 'game', game: game('final', 'final', '2026-10-01T17:00:00Z') },
      {
        type: 'game',
        game: game('later', 'scheduled', '2026-10-02T02:00:00Z'),
      },
      { type: 'game', game: game('live', 'live', '2026-10-01T23:00:00Z') },
    ])
    expect(orderedGames(s).map((g) => g.id)).toEqual(['live', 'later', 'final'])
  })

  it('orders upcoming Games by time, whatever form each start is in', () => {
    const s = applyEvents(
      emptyState(DAY),
      [
        ['b', '2026-10-01T23:00:30Z'],
        ['a', '2026-10-01T23:00Z'],
        ['c', '2026-10-01T23:01:00.000Z'],
      ].map(([id, startsAt]) => ({
        type: 'game' as const,
        game: game(id, 'scheduled', startsAt),
      })),
    )
    expect(orderedGames(s).map((g) => g.id)).toEqual(['a', 'b', 'c'])
  })
})

describe('readMarkerIndex', () => {
  const items = [
    item('c', '2026-10-01T23:30:00Z'),
    item('b', '2026-10-01T23:20:00Z'),
    item('a', '2026-10-01T23:10:00Z'),
  ]

  it('sits above the first item already seen', () => {
    expect(readMarkerIndex(items, '2026-10-01T23:20:00Z')).toBe(1)
    expect(readMarkerIndex(items, '2026-10-01T23:25:00Z')).toBe(1)
  })

  it('is hidden when nothing is new, nothing was seen, or there is no marker', () => {
    expect(readMarkerIndex(items, '2026-10-01T23:30:00Z')).toBeNull()
    expect(readMarkerIndex(items, '2026-10-01T22:00:00Z')).toBeNull()
    expect(readMarkerIndex(items, null)).toBeNull()
  })
})

describe('applyEventsToPages', () => {
  it('replaces an item wherever it is cached, adds new ones to the newest page, and removes', () => {
    const pages = [
      { items: [item('b', '2026-10-01T23:20:00Z')], nextBefore: 'x' },
      { items: [item('a', '2026-10-01T23:10:00Z')], nextBefore: null },
    ]
    const next = applyEventsToPages(pages, [
      {
        type: 'upsert',
        item: item('a', '2026-10-01T23:10:00Z', 0, { description: 'E6' }),
      },
      { type: 'upsert', item: item('c', '2026-10-01T23:30:00Z') },
      { type: 'remove', id: 'b', gameId: 'g1' },
    ])
    expect(next[0].items.map((i) => i.id)).toEqual(['c'])
    expect(next[1].items[0].description).toBe('E6')
    expect(pages[1].items[0].description).toBe('a') // inputs untouched
  })
})

// applyEventsToPages as it was, copying every page up front and on each
// event (verbatim), to hold the copy-on-write version to the same answer.
function oldApplyEventsToPages<TPage extends { items: Array<TimelineItem> }>(
  pages: ReadonlyArray<TPage>,
  events: ReadonlyArray<TimelineEvent>,
): Array<TPage> {
  let next = pages.map((p) => ({ ...p, items: [...p.items] }))
  for (const event of events) {
    if (event.type === 'upsert') {
      let replaced = false
      next = next.map((p) => ({
        ...p,
        items: p.items.map((i) => {
          if (i.id !== event.item.id) return i
          replaced = true
          return keepStakes(i, event.item)
        }),
      }))
      if (!replaced && next.length > 0) next[0].items.unshift(event.item)
    } else if (event.type === 'remove') {
      next = next.map((p) => ({
        ...p,
        items: p.items.filter((i) => i.id !== event.id),
      }))
    }
  }
  return next
}

/** Deep-frozen, so any write to an input throws. */
function frozen<T>(value: T): T {
  if (value && typeof value === 'object') {
    for (const v of Object.values(value)) frozen(v)
    Object.freeze(value)
  }
  return value
}

// Cached pages as a rule: up to three pages over the same five ids (an id
// can sit on two pages), some items carrying the Viewer's Stakes.
const genPages = gen.array(
  gen
    .array(
      gen.record({ id: genId, staked: gen.bool() }).map(({ id, staked }) =>
        item(id, '2026-10-01T23:00:00Z', 0, {
          description: `held ${id}`,
          ...(staked && {
            stakes: { affectsMe: true, fantasy: null, legs: [] },
          }),
        }),
      ),
      { maxLength: 5 },
    )
    .map((items) => ({ items, nextBefore: null as string | null })),
  { maxLength: 3 },
)

describe('applyEventsToPages, copying only what changes', () => {
  propTest(
    'answers exactly as copying every page did, never writing its inputs',
    property(genPages, genEvents, (pages, events, cx) => {
      cx.collect(
        events.every((e) => e.type === 'game') ? 'Games only' : 'Plays',
      )
      const input = frozen(structuredClone(pages))
      expect(applyEventsToPages(input, events)).toEqual(
        oldApplyEventsToPages(structuredClone(pages), events),
      )
    }),
  )

  propTest(
    'passes every page no event touches through as it was',
    property(genPages, genEvents, (pages, events) => {
      const next = applyEventsToPages(pages, events)
      const touched = new Set(
        events.flatMap((e) =>
          e.type === 'upsert' ? [e.item.id] : e.type === 'remove' ? [e.id] : [],
        ),
      )
      // The newest page also takes any upsert new to every page.
      const upserts = events.some((e) => e.type === 'upsert')
      next.forEach((page, k) => {
        const hit = pages[k].items.some((i) => touched.has(i.id))
        if (!hit && !(k === 0 && upserts)) expect(page).toBe(pages[k])
      })
    }),
  )

  it('copies nothing for a frame of scores', () => {
    const pages = [{ items: [item('a', '2026-10-01T23:00:00Z')] }]
    const next = applyEventsToPages(pages, [
      { type: 'game', game: game('a', 'live', '2026-10-01T23:00:00Z') },
    ])
    expect(next).not.toBe(pages)
    expect(next[0]).toBe(pages[0])
  })
})
