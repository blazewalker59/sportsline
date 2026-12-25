/** The per-token limits on /mcp and /api/v1. */

import { describe, expect, it } from 'vitest'
import type { Allowance, RateWindow } from '@/lib/agents/rateLimit'
import { hit, hitAllowance } from '@/lib/agents/rateLimit'

describe('hit', () => {
  it('allows the limit in a window, then says how long to wait', () => {
    const windows = new Map<string, RateWindow>()
    const at = 1_000_000
    for (let i = 0; i < 3; i++) expect(hit(windows, 't', at, 3)).toBe(0)
    expect(hit(windows, 't', at + 15_500, 3)).toBe(45)
    // Other tokens count apart.
    expect(hit(windows, 'u', at + 15_500, 3)).toBe(0)
    // A new window starts a minute after the first request.
    expect(hit(windows, 't', at + 59_999, 3)).toBe(1)
    expect(hit(windows, 't', at + 60_000, 3)).toBe(0)
  })
})

describe('hitAllowance', () => {
  const at = 1_000_000
  /** How many of `n` requests are let through. */
  const passed = (
    windows: Map<string, RateWindow>,
    allowance: Allowance,
    n: number,
    now = at,
  ) =>
    Array.from({ length: n }, () =>
      hitAllowance(windows, 't', allowance, now),
    ).filter((wait) => wait === 0).length

  it('gives an Agent 60 and a device 180, at most 60 of them actions', () => {
    expect(passed(new Map(), 'agent', 200)).toBe(60)
    expect(passed(new Map(), 'device', 200)).toBe(180)
    expect(passed(new Map(), 'device-action', 200)).toBe(60)
  })

  it('counts actions in the device’s 180', () => {
    const windows = new Map<string, RateWindow>()
    expect(passed(windows, 'device-action', 60)).toBe(60)
    expect(passed(windows, 'device', 200)).toBe(120)
    // Actions don't go past the whole either.
    expect(hitAllowance(windows, 't', 'device-action', at)).toBe(60)
    expect(passed(windows, 'device-action', 100, at + 60_000)).toBe(60)
  })
})
