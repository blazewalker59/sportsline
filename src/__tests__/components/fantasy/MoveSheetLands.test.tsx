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

const sheet = (intent: MoveIntent, isNow: boolean) => {
  const options: MoveOptions = {
    enabled: true,
    roster: [],
    budget: null,
    landsOn: { period: 68, date: '2026-12-26', isNow },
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
  it('shows the day an add lands, only when it isn’t today', () => {
    expect(sheet({ kind: 'add', player }, false)).toContain('In Sat')
    expect(sheet({ kind: 'add', player }, true)).not.toContain('Sat')
  })

  it('gives a claim no day', () => {
    expect(sheet({ kind: 'claim', player }, false)).not.toContain('Sat')
  })
})
