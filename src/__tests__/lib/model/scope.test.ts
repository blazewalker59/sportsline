import { describe, expect, it } from 'vitest'
import type { Follow } from '@/lib/model/timeline'
import {
  SCOPE_TABS,
  chooseScope,
  defaultScope,
  neighborScope,
  parseScope,
  scopeFollows,
  scopeStops,
  scopeTab,
} from '@/lib/model/scope'
import { DEFAULT_FOLLOWS } from '@/lib/model/timeline'

const mine: Array<Follow> = [{ kind: 'team', teamId: 'tm_pit' }]

describe('Scope', () => {
  it('names Following to the native apps for a Viewer who follows something', () => {
    expect(defaultScope(mine)).toBe('following')
    expect(defaultScope([])).toBe('all')
  })

  it('maps each Scope to the Follows its Timeline is fetched with', () => {
    expect(scopeFollows('all', mine)).toBe(DEFAULT_FOLLOWS)
    expect(scopeFollows('following', mine)).toEqual(mine)
    expect(scopeFollows('following', [])).toBe(DEFAULT_FOLLOWS)
    expect(scopeFollows('nhl', mine)).toEqual([
      { kind: 'league', league: 'nhl' },
    ])
  })

  it('parses only known Scopes', () => {
    expect(parseScope('mlb')).toBe('mlb')
    expect(parseScope('following')).toBe('following')
    expect(parseScope('xfl')).toBeUndefined()
  })
})

describe('college Scopes (opt-in)', () => {
  const optIns = [
    {
      league: 'cfb' as const,
      follow: { kind: 'game' as const, gameId: 'gm_uga' },
    },
    {
      league: 'cfb' as const,
      follow: { kind: 'team' as const, teamId: 'tm_bama' },
    },
  ]

  it('cover only what the Viewer opted into, never the whole League', () => {
    expect(scopeFollows('cfb', [], undefined, [], [], optIns)).toEqual([
      { kind: 'game', gameId: 'gm_uga' },
      { kind: 'team', teamId: 'tm_bama' },
    ])
    expect(scopeFollows('cfb', [])).toEqual([])
  })

  it('put the opt-ins in All, beside the other Leagues as a whole', () => {
    expect(scopeFollows('all', [], ['nfl', 'cfb'], [], [], optIns)).toEqual([
      { kind: 'league', league: 'nfl' },
      { kind: 'game', gameId: 'gm_uga' },
      { kind: 'team', teamId: 'tm_bama' },
    ])
  })
})

describe('the nav’s Scope tabs', () => {
  it('are Games, Predictions and Fantasy, in that order', () => {
    expect(SCOPE_TABS).toEqual(['all', 'predictions', 'fantasy'])
  })

  it.each([
    ['following', 'all'],
    ['predictions', 'predictions'],
    ['fantasy', 'fantasy'],
    ['all', 'all'],
    ['nfl', 'all'],
    ['cfb', 'all'],
  ] as const)('puts %s under the %s tab', (scope, tab) => {
    expect(scopeTab(scope)).toBe(tab)
  })
})

describe('chooseScope', () => {
  it('takes the asked-for Scope, then the remembered one, then All', () => {
    expect(
      chooseScope({ requested: 'nba', stored: 'fantasy', viewerFollows: [] }),
    ).toBe('nba')
    expect(chooseScope({ stored: 'fantasy', viewerFollows: [] })).toBe(
      'fantasy',
    )
    expect(chooseScope({ viewerFollows: mine })).toBe('all')
    expect(chooseScope({ viewerFollows: [] })).toBe('all')
  })

  it('remembers Following only while someone is followed', () => {
    const stored = 'following'
    expect(chooseScope({ stored, viewerFollows: mine })).toBe('following')
    expect(chooseScope({ stored, viewerFollows: [] })).toBe('all')
  })

  it('keeps a Scope with nothing behind it (its tab offers to set it up)', () => {
    expect(chooseScope({ requested: 'following', viewerFollows: [] })).toBe(
      'following',
    )
    expect(chooseScope({ stored: 'predictions', viewerFollows: [] })).toBe(
      'predictions',
    )
  })

  it('reads one Prediction or Matchup narrowed to as its Scope', () => {
    expect(
      chooseScope({ requested: 'all', predictionId: 'p1', viewerFollows: [] }),
    ).toBe('predictions')
    expect(chooseScope({ matchupId: 'espn-1', viewerFollows: [] })).toBe(
      'fantasy',
    )
  })
})

describe('swiping between Scopes', () => {
  it('steps through all three tabs in the nav’s order, by Games’ filter', () => {
    expect(scopeStops('nfl')).toEqual(['nfl', 'predictions', 'fantasy'])
    expect(scopeStops('all')).toEqual(['all', 'predictions', 'fantasy'])
  })

  it('steps to the next or previous tab, and stops at the ends', () => {
    const stops = scopeStops('nfl')
    expect(neighborScope(stops, 'nfl', 1)).toBe('predictions')
    expect(neighborScope(stops, 'predictions', -1)).toBe('nfl')
    expect(neighborScope(stops, 'fantasy', 1)).toBeNull()
    expect(neighborScope(stops, 'nfl', -1)).toBeNull()
  })

  it('treats any filter as the Games tab', () => {
    const stops = scopeStops('nfl')
    expect(neighborScope(stops, 'cfb', 1)).toBe('predictions')
    expect(neighborScope(stops, 'following', 1)).toBe('predictions')
    expect(neighborScope(stops, 'mlb', -1)).toBeNull()
  })
})
