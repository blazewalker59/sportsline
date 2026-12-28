import { describe, expect, it, vi } from 'vitest'
import type { FollowEntry, ViewerState } from '@/lib/viewer/server'
import { DEFAULT_LEAGUE_SETTINGS } from '@/lib/model/leagues'
import { openingSource, timelineSourceKey } from '@/lib/timeline/queries'

vi.mock('@/lib/timeline/server', () => ({
  getTimeline: vi.fn(),
  getGames: vi.fn(),
}))

const phillies: FollowEntry = {
  follow: { kind: 'team', teamId: 'phi' },
  label: 'Phillies',
  detail: null,
  league: 'mlb',
  logoUrl: null,
}

function state(
  follows: Array<FollowEntry>,
  hidden: ViewerState['leagues']['hidden'] = [],
): ViewerState {
  return {
    viewer: { id: 'v', name: 'V', image: null, email: 'v@example.com' },
    follows,
    readAt: null,
    leagues: { ...DEFAULT_LEAGUE_SETTINGS, hidden },
  }
}

const scopeOf = (source: ReturnType<typeof openingSource>) =>
  source && 'scope' in source ? source.scope : null

describe('openingSource', () => {
  it('opens on the filter last chosen', () => {
    const source = openingSource(state([phillies]), undefined, 'following')
    expect(scopeOf(source)).toBe('following')
    // Keyed by what Following's Follows depend on: the Viewer's Follows.
    expect(timelineSourceKey(source!)).toContain('phi')
  })

  it('opens on All at first, keyed by the visible Leagues', () => {
    const shown = openingSource(state([], ['nba']), undefined)
    expect(scopeOf(shown)).toBe('all')
    expect(scopeOf(openingSource(state([phillies]), undefined))).toBe('all')
    const everything = openingSource(state([]), undefined)
    expect(timelineSourceKey(shown!)).not.toBe(timelineSourceKey(everything!))
  })

  it('reads Following with nothing followed: the server says to set it up', () => {
    expect(scopeOf(openingSource(state([]), 'following'))).toBe('following')
  })

  it('takes the Scope asked for', () => {
    expect(scopeOf(openingSource(state([phillies]), 'nhl'))).toBe('nhl')
  })

  it('leaves Scopes that load in the browser alone', () => {
    expect(openingSource(state([phillies]), 'predictions')).toBeNull()
    expect(openingSource(state([phillies]), 'fantasy')).toBeNull()
  })
})
