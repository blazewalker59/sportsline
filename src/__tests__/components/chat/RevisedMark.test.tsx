// @vitest-environment happy-dom
import { cleanup, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderScreen } from '../screenHarness'
import { gameSummary, play } from '../timeline/fixtures'
import type { TimelineItem } from '@/lib/model/timeline'
import { PlayBubble } from '@/components/chat/ChatParts'

vi.mock('@/lib/ops/useClientErrors', () => ({ sendClientError: vi.fn() }))
afterEach(cleanup)

const AT = '2026-11-29T23:05:00Z'

async function bubble(over: Partial<TimelineItem>) {
  const item = play(gameSummary({ id: 'g1' }, '2026-11-29'), {
    id: 'p1',
    description: 'Grounds out',
    ...over,
  })
  renderScreen(() => (
    <PlayBubble item={item} align="left" position="single" reactable={false} />
  ))
  return await screen.findByRole('link')
}

describe('a revised Play', () => {
  it('has a quiet bar and says so to a screen reader when it matters', async () => {
    const link = await bubble({ revisedAt: AT, revisedFacts: ['yards'] })
    expect(link.querySelector('[data-revised]')).not.toBeNull()
    expect(link.textContent).toMatch(/Revised$/)
    expect(link.textContent).not.toContain('updated')
  })

  it('has nothing when nothing that matters changed', async () => {
    const link = await bubble({ revisedAt: AT, revisedFacts: [] })
    expect(link.querySelector('[data-revised]')).toBeNull()
    expect(link.textContent).not.toMatch(/revised|updated/i)
  })

  it('has nothing when a server doesn’t say, or the Play is struck through', async () => {
    expect(
      (await bubble({ revisedAt: AT })).querySelector('[data-revised]'),
    ).toBeNull()
    cleanup()
    const struck = await bubble({
      revisedFacts: ['score'],
      status: 'overturned',
    })
    expect(struck.querySelector('[data-revised]')).toBeNull()
  })
})
