import { afterEach, describe, expect, it, vi } from 'vitest'
import summaryFixture from '../../../fixtures/nfl/live-401872964.json'
import playsFixture from '../../../fixtures/nfl/live-401872964-plays.json'
import {
  CORE_REFUSED_MS,
  forgetCoreRefusals,
  nflAdapter,
} from '@/lib/sources/nfl'

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status })

/** Core API calls made since the last stub. */
let coreCalls = 0

function espn(coreStatus: number) {
  coreCalls = 0
  vi.stubGlobal('fetch', (url: string) => {
    if (!url.includes('/summary?')) coreCalls++
    return Promise.resolve(
      url.includes('/summary?')
        ? json(summaryFixture)
        : coreStatus === 200
          ? json(playsFixture)
          : json({}, coreStatus),
    )
  })
}

describe('NFL snapshot', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
    vi.useRealTimers()
    forgetCoreRefusals()
  })

  it('reads Plays and who was involved from the core API', async () => {
    espn(200)
    const game = await nflAdapter.snapshot('401872964')
    expect(game.fallback).toBeUndefined()
    expect(
      game.items.some((i) => i.kind === 'play' && i.involved.length > 0),
    ).toBe(true)
  })

  it('falls back on the summary when the core API refuses, and says so', async () => {
    espn(403)
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    const game = await nflAdapter.snapshot('401872964')
    expect(game.fallback).toMatch(/ESPN core plays unavailable: ESPN 403/)
    const plays = game.items.filter((i) => i.kind === 'play')
    expect(plays.length).toBeGreaterThan(100)
    // Only the latest play names its players in the summary.
    expect(plays.filter((p) => p.involved.length > 0)).toHaveLength(1)
  })

  it('leaves a refusing core API alone for half an hour, then asks again', async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(Date.parse('2026-12-19T19:40:00Z'))
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    espn(403)
    await nflAdapter.snapshot('401872964')
    expect(coreCalls).toBe(1)
    // Later polls skip it, still saying why they fell back.
    vi.setSystemTime(Date.now() + CORE_REFUSED_MS - 1_000)
    const skipped = await nflAdapter.snapshot('401872964')
    expect(coreCalls).toBe(1)
    expect(skipped.fallback).toMatch(/ESPN core plays unavailable: ESPN 403/)
    // Past the half hour it's asked again; answering ends the fallback.
    espn(200)
    vi.setSystemTime(Date.now() + 2_000)
    const back = await nflAdapter.snapshot('401872964')
    expect(coreCalls).toBe(1)
    expect(back.fallback).toBeUndefined()
  })

  it('asks again on the next poll after any other failure', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    espn(500)
    await nflAdapter.snapshot('401872964')
    await nflAdapter.snapshot('401872964')
    expect(coreCalls).toBe(2)
  })
})
