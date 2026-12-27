// @vitest-environment happy-dom
import { cleanup, render } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import type { GamePreview as Preview } from '@/lib/games/preview'
import type { GameSummary } from '@/lib/model/timeline'
import { GamePreview } from '@/components/games/GamePreview'

afterEach(cleanup)

const team = (id: string) => ({ id, abbreviation: id, logoUrl: null })
const game = {
  startsAt: '2026-12-28T18:00:00Z',
  awayTeam: team('NYG'),
  homeTeam: team('DET'),
} as unknown as GameSummary
const none = { record: null, venueRecord: null, form: [], injuries: [] }
const empty: Preview = {
  venue: null,
  channels: [],
  line: null,
  overUnder: null,
  homeChance: null,
  series: null,
  away: none,
  home: none,
  leaders: [],
}

describe('GamePreview', () => {
  it('shows only what there is', () => {
    const { container } = render(<GamePreview game={game} preview={empty} />)
    expect(container.textContent).toMatch(/Dec 28/)
    expect(container.textContent).not.toMatch(/Win chance|Leaders|Injuries|—/)
  })

  it('has both chances add up, never to a sure thing', () => {
    const { getByRole } = render(
      <GamePreview game={game} preview={{ ...empty, homeChance: 0.999 }} />,
    )
    expect(getByRole('img', { name: 'NYG 1%, DET 99%' })).toBeTruthy()
  })
})
