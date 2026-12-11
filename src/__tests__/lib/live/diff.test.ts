import { describe, expect, it } from 'vitest'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/vitest'
import type { SourcePlay } from '@/lib/model/types'
import type { ItemChange, SeenItem } from '@/lib/live/diff'
import {
  MAX_REMOVALS_PER_POLL,
  diffItems,
  fingerprint,
  involvedShare,
  keepInvolved,
} from '@/lib/live/diff'

function play(key: string, overrides: Partial<SourcePlay> = {}): SourcePlay {
  return {
    kind: 'play',
    key,
    sequence: 1,
    occurredAt: '2026-10-01T00:00:00Z',
    segmentLabel: 'Top 1st',
    score: { away: 0, home: 0 },
    description: 'Groundout',
    playType: 'field_out',
    significance: 'routine',
    side: 'away',
    involved: [],
    credits: [],
    detail: null,
    ...overrides,
  }
}

function seenFrom(...items: Array<SourcePlay>): Map<string, SeenItem> {
  return new Map(
    items.map((i) => [i.key, { id: `id-${i.key}`, ...fingerprint(i) }]),
  )
}

// diffItems as a rule over every seen set and Source reply: five keys (one
// more than a glitch needs: MAX_REMOVALS_PER_POLL + 1 gone, one kept), tiny
// pools of descriptions, scores and significance, so Revisions, Overturns
// and Removals collide often.
const KEYS = ['a', 'b', 'c', 'd', 'e'] as const

const genPlay = (key: string) =>
  gen
    .record({
      description: gen.constantFrom('Groundout', 'Single', 'Reversed'),
      away: gen.int({ min: 0, max: 1 }),
      significance: gen.constantFrom<SourcePlay['significance']>(
        'routine',
        'scoring',
      ),
    })
    .map(({ description, away, significance }) =>
      play(key, { description, significance, score: { away, home: 0 } }),
    )

/** One optional play per key: a Source never repeats a key in one reply. */
const genPlays = gen
  .tuple(...KEYS.map((k) => gen.option(genPlay(k))))
  .map((ps) => ps.filter((p): p is SourcePlay => p != null))

/** Applies a poll's changes to what was seen, as LiveGame does. */
function apply(
  seen: ReadonlyMap<string, SeenItem>,
  changes: ReadonlyArray<ItemChange>,
): Map<string, SeenItem> {
  const next = new Map(seen)
  for (const c of changes) {
    if (c.type === 'removed') next.delete(c.key)
    else
      next.set(c.item.key, { id: `id-${c.item.key}`, ...fingerprint(c.item) })
  }
  return next
}

const hashes = (m: ReadonlyMap<string, SeenItem>) =>
  Object.fromEntries([...m].map(([k, v]) => [k, v.hash]))

describe('diffItems', () => {
  propTest(
    'applying the changes yields the current items, except glitch Removals',
    property(genPlays, genPlays, (before, current, cx) => {
      const seen = seenFrom(...before)
      const changes = diffItems(seen, current)
      const due = [...seen.keys()].filter(
        (k) => !current.some((i) => i.key === k),
      )
      const glitch = current.length === 0 || due.length > MAX_REMOVALS_PER_POLL
      cx.collect(
        glitch ? 'glitch' : due.length > 0 ? 'removals' : 'no-removals',
      )
      for (const c of changes) cx.collect(c.type)

      const keys = changes.map((c) =>
        c.type === 'removed' ? c.key : c.item.key,
      )
      expect(new Set(keys).size, 'no key in two changes').toBe(keys.length)

      const after = apply(seen, changes)
      const want = new Map(seen)
      for (const i of current)
        want.set(i.key, { id: `id-${i.key}`, ...fingerprint(i) })
      if (!glitch) for (const k of due) want.delete(k)
      else
        expect(
          changes.filter((c) => c.type === 'removed'),
          'glitch poll removes nothing',
        ).toEqual([])
      expect(hashes(after), 'seen matches the Source').toEqual(hashes(want))

      // A glitch poll's skipped Removals stay a glitch the second time.
      expect(diffItems(after, current), 'idempotent').toEqual([])

      for (const c of changes) {
        if (c.type !== 'overturned' && c.type !== 'revised') continue
        const undoesScore = c.seen.scoring && !fingerprint(c.item).scoring
        expect(c.type === 'overturned', 'Overturn iff a score is undone').toBe(
          undoesScore,
        )
      }
    }),
  )
})

describe('keepInvolved', () => {
  const allen = { sourceId: '1', name: 'Josh Allen', role: 'passer' }
  const seen = new Map<string, SeenItem>([
    ['a', { id: 'id-a', ...fingerprint(play('a')), involved: [allen] }],
  ])

  it('keeps the players a play was seen with when it now has none', () => {
    const [a] = keepInvolved(seen, [play('a')])
    expect(a.kind === 'play' && a.involved).toEqual([allen])
    // So it reads as unchanged, not a Revision dropping its players.
    expect(
      diffItems(seen, keepInvolved(seen, [play('a', { involved: [allen] })])),
    ).toEqual(diffItems(seen, [play('a', { involved: [allen] })]))
  })

  it('takes what the Source names now, and leaves unseen plays alone', () => {
    const cook = { sourceId: '2', name: 'James Cook', role: 'rusher' }
    const [a, b] = keepInvolved(seen, [
      play('a', { involved: [cook] }),
      play('b'),
    ])
    expect(a.kind === 'play' && a.involved).toEqual([cook])
    expect(b.kind === 'play' && b.involved).toEqual([])
  })
})

describe('involvedShare', () => {
  it('is the share of plays naming anyone, and nothing without plays', () => {
    const allen = { sourceId: '1', name: 'Josh Allen', role: 'passer' }
    expect(involvedShare([play('a', { involved: [allen] }), play('b')])).toBe(
      0.5,
    )
    expect(involvedShare([])).toBeNull()
  })
})
