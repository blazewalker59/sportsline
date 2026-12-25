import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it, vi } from 'vitest'
import type { ReactNode } from 'react'
import type { MoveIntent } from '@/components/fantasy/MoveSheet'
import type { MoveOptions } from '@/lib/fantasy/rosterMoves'
import { MoveSheet } from '@/components/fantasy/MoveSheet'

vi.mock('@/components/chat/Sheet', () => ({
  Sheet: ({ children }: { children: ReactNode }) => <div>{children}</div>,
}))

const player = {
  espnId: 11,
  name: 'Keegan Murray',
  positionId: 4,
  proTeamId: 23,
  injury: null,
  owned: 50,
  ownedChange: null,
  waivers: false,
  projected: null,
}

const sheet = (
  intent: MoveIntent,
  isNow: boolean,
  date: string | null = '2026-12-26',
) => {
  const options: MoveOptions = {
    enabled: true,
    roster: [],
    budget: null,
    landsOn: { period: 68, date, isNow },
    moves: [],
  }
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <MoveSheet
        leagueId="l"
        sport="basketball"
        options={options}
        intent={intent}
        onClose={() => {}}
      />
    </QueryClientProvider>,
  )
}

describe('MoveSheet', () => {
  it('says once when the move takes effect', () => {
    const later = sheet({ kind: 'add', player }, false)
    expect(later.split('Takes effect Saturday, December 26')).toHaveLength(2)
    expect(sheet({ kind: 'add', player }, true)).toContain('Takes effect today')
    expect(sheet({ kind: 'claim', player }, false)).toContain(
      'Takes effect when waivers run, if your claim wins',
    )
  })

  it('leaves the line out when the day isn’t known', () => {
    expect(sheet({ kind: 'add', player }, false, null)).not.toContain(
      'Takes effect',
    )
  })

  it('marks who’s added with a + read as “Add”, and names the button', () => {
    const html = sheet({ kind: 'add', player }, true)
    expect(html).toMatch(/aria-label="Add"[^>]*>\+</)
    expect(html).toContain('Confirm add<')
    expect(sheet({ kind: 'drop' }, true)).toContain('Confirm drop<')
  })
})
