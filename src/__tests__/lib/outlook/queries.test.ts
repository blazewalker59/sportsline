import { describe, expect, it, vi } from 'vitest'
import type { GameSummary, TimelineEvent } from '@/lib/model/timeline'
import { movesOutlook, outlookQuery } from '@/lib/outlook/queries'

vi.mock('@/lib/outlook/server', () => ({ getOutlook: vi.fn() }))

const games: Array<Pick<GameSummary, 'id' | 'stakes'>> = [
  { id: 'bet', stakes: ['prediction'] },
  { id: 'fan', stakes: ['following'] },
  { id: 'team', stakes: ['following', 'fantasy'] },
  { id: 'none' },
]
const score = (id: string) =>
  ({ type: 'game', game: { id } }) as unknown as TimelineEvent
const play = (gameId: string) =>
  ({ type: 'upsert', item: { gameId } }) as unknown as TimelineEvent

describe('when the Outlook is read again', () => {
  it('is for a play or score in a Game with a Prediction or Starter', () => {
    expect(movesOutlook([score('bet')], games)).toBe(true)
    expect(movesOutlook([play('team')], games)).toBe(true)
    expect(movesOutlook([play('none'), score('bet')], games)).toBe(true)
  })
  it('isn’t for one only followed, or not theirs', () => {
    expect(movesOutlook([score('fan'), play('none')], games)).toBe(false)
    expect(movesOutlook([play('elsewhere')], games)).toBe(false)
    expect(movesOutlook([], games)).toBe(false)
  })
  it('is kept by the Games filter', () => {
    expect(outlookQuery('all').queryKey).toEqual(['outlook', 'all'])
    expect(outlookQuery('nba').queryKey).toEqual(['outlook', 'league:nba'])
  })
})
