import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { GameSummary } from '@/lib/model/timeline'
import { clearKalshiLines, readGameKalshi } from '@/lib/games/kalshi'

vi.mock('@/lib/ops/errors', () => ({
  reportError: () => Promise.resolve(),
  adminEmails: () => [],
}))
beforeEach(clearKalshiLines)

const game = {
  id: 'gm_1',
  league: 'nba',
  startsAt: '2026-12-28T00:00:00Z',
  awayTeam: { abbreviation: 'BKN', name: 'Brooklyn Nets' },
  homeTeam: { abbreviation: 'NY', name: 'New York Knicks' },
} as GameSummary
const at = {} as never

describe('readGameKalshi', () => {
  it('asks once for a while, and keeps the page without a price it can’t read', async () => {
    const asked: Array<string> = []
    const get = <T>(path: string) => {
      asked.push(path.split('&')[0])
      if (path.startsWith('/markets')) return Promise.reject(new Error('503'))
      const list = [
        {
          event_ticker: 'KXNBAGAME-26DEC27BKNNYK',
          title: 'Brooklyn vs New York',
          sub_title: 'BKN vs NYK (Dec 27)',
        },
      ]
      return Promise.resolve({ events: list } as T)
    }
    const read = (now: number) => readGameKalshi(at, game, { now, get })
    expect(await read(0)).toMatchObject({ winner: null, spread: null })
    await read(1_000)
    expect(asked).toEqual([
      '/events?series_ticker=KXNBAGAME',
      '/markets?event_ticker=KXNBAGAME-26DEC27BKNNYK',
      '/markets?event_ticker=KXNBASPREAD-26DEC27BKNNYK',
      '/markets?event_ticker=KXNBATOTAL-26DEC27BKNNYK',
    ])
  })

  it('has nothing when Kalshi fails, or there’s no account to ask with', async () => {
    const get = () => Promise.reject(new Error('down'))
    expect(await readGameKalshi(at, game, { get })).toBeNull()
    clearKalshiLines()
    expect(await readGameKalshi(at, game)).toBeNull()
  })
})
