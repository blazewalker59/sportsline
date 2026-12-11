import { describe, expect, it } from 'vitest'
import { whenText } from '@/components/fantasy/HistoryView'

describe('whenText', () => {
  it('says week in football and matchup elsewhere', () => {
    expect(whenText('football', 2024, 7, 'regular')).toBe('2024 · Week 7')
    expect(whenText('baseball', 2025, 21, 'playoff')).toBe(
      '2025 · Matchup 21 · Playoffs',
    )
  })
})
