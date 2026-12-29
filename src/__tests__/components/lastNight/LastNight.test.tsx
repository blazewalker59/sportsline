// @vitest-environment happy-dom
import { cleanup, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderScreen } from '../screenHarness'
import type { LastNight } from '@/lib/lastNight/server'
import { nightCardUp } from '@/components/lastNight/LastNightCard'
import { Recap } from '@/components/lastNight/LastNightScreen'
import { nightMorning } from '@/lib/lastNight/morning'

vi.mock('@/lib/kalshi/predictionViews', () => ({
  getPredictions: () => Promise.resolve([]),
  getPredictionRecord: () => Promise.resolve([]),
}))

const night = (over: Partial<LastNight> = {}): LastNight => ({
  sportsDay: '2027-01-08',
  eventful: true,
  dismissed: false,
  cardUntil: '2027-01-09T17:00:00.000Z',
  predictions: { total: 0, won: 0, lost: 0, staked: 0, rows: [] },
  matchups: [],
  moments: [],
  ...over,
})

describe('the card', () => {
  const at = Date.parse('2027-01-09T13:05:00Z')
  it('is up in the morning after a night with something in it', () => {
    expect(nightCardUp(night(), at)).toBe(true)
    expect(nightCardUp(night({ eventful: false }), at)).toBe(false)
    expect(nightCardUp(night({ dismissed: true }), at)).toBe(false)
    expect(nightCardUp(night(), Date.parse('2027-01-09T17:00:00Z'))).toBe(false)
  })
  it('is only asked for between 6am and noon Eastern', () => {
    const asked = (iso: string) => nightMorning(Date.parse(iso))
    expect(asked('2027-01-09T10:59:00Z')).toBe(false)
    expect(asked('2027-01-09T11:00:00Z')).toBe(true)
    expect(asked('2027-01-09T16:59:00Z')).toBe(true)
    expect(asked('2027-01-09T17:00:00Z')).toBe(false)
    expect(asked('2027-07-09T10:00:00Z')).toBe(true)
  })
})

describe('the recap', () => {
  afterEach(cleanup)
  const text = () => document.body.textContent.replaceAll('\u00a0', ' ')

  it('says a quiet night plainly', async () => {
    renderScreen(() => (
      <Recap
        night={night({
          matchups: [
            {
              leagueId: 'l1',
              league: 'Hardwood Heroes',
              mine: { name: 'A', score: 702.5 },
              opponent: { name: 'B', score: 818 },
              was: { mine: 702.5, opponent: 818 },
              moved: false,
              categories: null,
            },
          ],
        })}
      />
    ))
    await screen.findByText('Matchups')
    expect(text()).toContain('None settled')
    expect(text()).toContain('No change')
    expect(text()).toContain('702.5 – 818.0')
    expect(screen.queryByText('What decided it')).toBeNull()
  })

  it('leaves out a total that isn’t known, and where a night began', async () => {
    renderScreen(() => (
      <Recap
        night={night({
          predictions: {
            total: null,
            won: 0,
            lost: 1,
            staked: 10,
            rows: [
              {
                id: 'p',
                title: 'Boston over NY',
                note: '$10.00 in',
                outcome: 'Lost',
                pnl: -10.4,
              },
            ],
          },
          matchups: [
            {
              leagueId: 'l1',
              league: 'Corner Three Club',
              mine: { name: 'A', score: 6 },
              opponent: { name: 'B', score: 3 },
              was: null,
              moved: null,
              categories: [],
            },
          ],
        })}
      />
    ))
    await screen.findByText('Matchups')
    expect(text()).toContain('−$10.40')
    expect(text()).not.toContain('Was')
    expect(text()).toContain('1 lost · Staked $10.00')
  })
})
