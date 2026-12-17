/**
 * A Game's detail with the LiveHub's events applied: frames of Game updates
 * alone (scores) skip rebuilding and re-sorting the Plays, and every frame
 * answers exactly as the rebuild-everything version (kept verbatim below)
 * did, for details as the server reads them (Plays by sequence, unique
 * ids) and as earlier frames left them.
 */

import { describe, expect, it, vi } from 'vitest'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/vitest'
import type { Gen } from '@anomaly/tear/pbt'
import type { QueryClient } from '@tanstack/react-query'
import type { GameDetail } from '@/lib/games/server'
import type {
  GameSummary,
  TimelineEvent,
  TimelineItem,
} from '@/lib/model/timeline'
import { applyEventsToGames, applyGameEvents } from '@/lib/games/queries'

vi.mock('@/lib/games/server', () => ({
  getGameDetail: () => Promise.resolve(null),
  getPlayDetail: () => Promise.resolve(null),
}))

// The version before (verbatim but for a local's name).
function oldApplyGameEvents(
  detail: GameDetail,
  events: ReadonlyArray<TimelineEvent>,
): GameDetail {
  const items = new Map(detail.items.map((i) => [i.id, i]))
  let latest = detail.game
  for (const e of events) {
    if (e.type === 'upsert') items.set(e.item.id, e.item)
    else if (e.type === 'remove') items.delete(e.id)
    else latest = e.game
  }
  return {
    ...detail,
    game: latest,
    items: [...items.values()].sort((a, b) => a.sequence - b.sequence),
  }
}

const DAY = '2026-10-01'

function item(id: string, sequence: number, description = id): TimelineItem {
  return {
    id,
    gameId: 'g1',
    league: 'nba',
    sportsDay: DAY,
    kind: 'play',
    side: 'home',
    sequence,
    occurredAt: `2026-10-01T23:00:${String(sequence % 60).padStart(2, '0')}Z`,
    segmentLabel: 'Q1',
    score: { away: 0, home: sequence },
    awayTeam: { id: 'a', abbreviation: 'BOS', logoUrl: null },
    homeTeam: { id: 'h', abbreviation: 'NYK', logoUrl: null },
    description,
    playType: 'shot',
    significance: 'routine',
    milestone: null,
    status: 'active',
    revisedAt: null,
    overturnOf: null,
    headline: null,
    summary: null,
    players: [],
    detail: null,
  }
}

function game(score: number, status = 'live'): GameSummary {
  return {
    id: 'g1',
    league: 'nba',
    sportsDay: DAY,
    status,
    startsAt: '2026-10-01T23:00:00Z',
    awayTeam: { id: 'a', abbreviation: 'BOS', name: 'Celtics', logoUrl: null },
    homeTeam: { id: 'h', abbreviation: 'NYK', name: 'Knicks', logoUrl: null },
    score: { away: 0, home: score },
    situation: null,
  }
}

/** A detail as the server reads it: Plays by sequence (ties kept), unique. */
const genDetail: Gen<GameDetail> = gen
  .array(gen.int({ min: 0, max: 6 }), { maxLength: 8 })
  .map((seqs) => ({
    game: game(0),
    box: null,
    items: seqs
      .map((seq, k) => item(`p${k}`, seq))
      .sort((a, b) => a.sequence - b.sequence),
  }))

const genEvent: Gen<TimelineEvent> = gen.oneOf(
  gen
    .record({
      id: gen.int({ min: 0, max: 9 }),
      seq: gen.int({ min: 0, max: 6 }),
      revised: gen.bool(),
    })
    .map(({ id, seq, revised }) => ({
      type: 'upsert' as const,
      item: item(`p${id}`, seq, revised ? 'revised' : `p${id}`),
    })),
  gen
    .int({ min: 0, max: 9 })
    .map((id) => ({ type: 'remove' as const, id: `p${id}`, gameId: 'g1' })),
  gen
    .record({
      score: gen.int({ min: 0, max: 120 }),
      status: gen.constantFrom('live', 'delayed', 'final'),
    })
    .map(({ score, status }) => ({
      type: 'game' as const,
      game: game(score, status),
    })),
)
const genFrames = gen.array(gen.array(genEvent, { maxLength: 5 }), {
  maxLength: 4,
})

describe('applyGameEvents', () => {
  propTest(
    'answers every frame exactly as rebuilding the Plays did',
    property(genDetail, genFrames, (detail, frames, cx) => {
      let now = detail
      let was = detail
      for (const frame of frames) {
        cx.collect(
          frame.every((e) => e.type === 'game') ? 'scores only' : 'Plays',
        )
        now = applyGameEvents(now, frame)
        was = oldApplyGameEvents(was, frame)
        expect(now).toEqual(was)
      }
    }),
  )

  it('keeps the Plays as they are for a frame of scores, the latest winning', () => {
    const detail: GameDetail = {
      game: game(0),
      box: null,
      items: [item('p0', 1), item('p1', 2)],
    }
    const next = applyGameEvents(detail, [
      { type: 'game', game: game(2) },
      { type: 'game', game: game(5, 'final') },
    ])
    expect(next.items).toBe(detail.items)
    expect(next.game).toEqual(game(5, 'final'))
    expect(detail.game).toEqual(game(0))
    expect(applyGameEvents(detail, [])).toEqual(detail)
  })

  it('hands each cached Game its own events, in order', () => {
    const writes: Array<[unknown, unknown]> = []
    const cache = new Map<string, GameDetail>([
      ['g1', { game: game(0), box: null, items: [item('p0', 1)] }],
    ])
    const client = {
      setQueryData: (
        key: readonly [string, string],
        update: (old: GameDetail | undefined) => unknown,
      ) => {
        writes.push([key, update(cache.get(key[1]))])
      },
    } as unknown as QueryClient
    const other = { ...item('q0', 1), gameId: 'g2' }
    applyEventsToGames(client, [
      { type: 'upsert', item: item('p1', 2) },
      { type: 'upsert', item: other },
      { type: 'game', game: game(3) },
      { type: 'remove', id: 'p0', gameId: 'g1' },
    ])
    expect(writes).toEqual([
      [['game', 'g1'], { game: game(3), box: null, items: [item('p1', 2)] }],
      [['game', 'g2'], undefined],
    ])
  })
})
