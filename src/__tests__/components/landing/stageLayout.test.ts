import { describe, expect, it } from 'vitest'
import { PLAYS } from '@/components/landing/plays'
import {
  COMPACT,
  WIDE,
  laneOf,
  slotPoint,
  slotVars,
} from '@/components/landing/stageLayout'

describe('stage layout', () => {
  it('lands the newest play front and center, the rest receding', () => {
    for (const layout of [COMPACT, WIDE]) {
      expect(slotPoint(layout, 0, 1)).toEqual({ x: 0, y: layout.front })
      for (let k = 1; k < layout.slots; k++) {
        expect(slotPoint(layout, k, 1).y).toBeLessThan(
          slotPoint(layout, k - 1, 1).y,
        )
      }
    }
  })

  it('never lets two resting plays share a spot, and keeps ~5 in view', () => {
    for (const layout of [COMPACT, WIDE]) {
      expect(layout.slots).toBeLessThanOrEqual(5)
      const points = [0, 1, 2, 3, 4]
        .slice(0, layout.slots)
        .map((k) => slotPoint(layout, k, laneOf(k)))
      const keys = new Set(points.map((p) => `${p.x},${p.y}`))
      expect(keys.size).toBe(points.length)
    }
  })

  it('alternates lanes, left and right of the rail', () => {
    expect([0, 1, 2, 3].map(laneOf)).toEqual([-1, 1, -1, 1])
    expect(slotPoint(WIDE, 2, -1).x).toBe(-slotPoint(WIDE, 2, 1).x)
  })

  it('gives the still the engine’s numbers, from the floor’s corner', () => {
    const p = slotPoint(WIDE, 1, 1)
    expect(slotVars(1, 1)['--hs-x-w']).toBe(`${p.x + WIDE.floorW / 2}px`)
    expect(slotVars(1, 1)['--hs-y-w']).toBe(`${p.y + WIDE.floorBack}px`)
  })
})

describe('demo plays', () => {
  it('beat boom, boom, BOOM: every third play is a game-turner', () => {
    PLAYS.forEach((p, i) => {
      expect(p.tier === 3).toBe(i % 3 === 2)
    })
  })

  it('score only for the side that made a Scoring Play', () => {
    for (const p of PLAYS) {
      const [a0, h0] = p.before
      const [a1, h1] = p.after
      if (p.kind === 'notable') {
        expect([a1, h1]).toEqual([a0, h0])
      } else if (p.side === 'away') {
        expect(a1).toBeGreaterThan(a0)
        expect(h1).toBe(h0)
      } else {
        expect(h1).toBeGreaterThan(h0)
        expect(a1).toBe(a0)
      }
    }
  })
})
