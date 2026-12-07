import { describe, expect, it } from 'vitest'
import type { Card } from '@/lib/liveActivity/format'
import type { Candidate, FocusSettings } from '@/lib/liveActivity/focus'
import {
  MIN_DWELL_MS,
  chooseFocus,
  fantasyKey,
  fantasyRank,
  gameKey,
  gameRank,
} from '@/lib/liveActivity/focus'

const NOW = 1_000_000_000
const AUTO: FocusSettings = {
  mode: 'auto',
  pinnedGameId: null,
  pinnedLeagueRowId: null,
}

const card = (end = false): Card => ({
  content: {
    title: 't',
    status: 's',
    detail: null,
    progress: null,
    symbol: 'build',
    accentColor: '#5ED8B7',
    style: 'hero',
  },
  end: end ? { status: 'Final', symbol: 'success' } : null,
  major: 'm',
  minor: 'n',
  league: 'nfl',
})

const cand = (key: string, rank: number, end = false): Candidate => ({
  key,
  rank,
  card: card(end),
})

const none = {
  prediction: false,
  mineStarters: 0,
  opponentStarters: 0,
  following: false,
  clutch: false,
}

describe('gameRank', () => {
  it('orders staked-in-Clutch > staked > followed-in-Clutch > followed > fantasy', () => {
    const stakedClutch = gameRank({ ...none, prediction: true, clutch: true })!
    const predicted = gameRank({ ...none, prediction: true })!
    const starters = gameRank({ ...none, mineStarters: 2 })!
    const followedClutch = gameRank({ ...none, following: true, clutch: true })!
    const followed = gameRank({ ...none, following: true })!
    const fantasy = fantasyRank(9)
    expect(stakedClutch).toBeGreaterThan(predicted)
    expect(predicted).toBeGreaterThan(starters)
    expect(followedClutch).toBeGreaterThan(followed)
    expect(followed).toBeGreaterThan(fantasy)
    // A followed Game in Clutch beats a calm staked one.
    expect(followedClutch).toBeGreaterThan(starters)
  })

  it('leaves out a Game the owner has nothing on', () => {
    expect(gameRank(none)).toBeNull()
    expect(gameRank({ ...none, clutch: true })).toBeNull()
  })
})

describe('chooseFocus', () => {
  it('picks the best when there’s no focus yet', () => {
    const got = chooseFocus(
      null,
      [cand('game:a', 35), cand('game:b', 60)],
      AUTO,
      NOW,
    )
    expect(got?.key).toBe('game:b')
  })

  it('keeps the focus until something clearly outranks it and it has held a while', () => {
    const current = { key: 'game:a', since: NOW - MIN_DWELL_MS - 1, rank: 50 }
    // Not by enough.
    expect(
      chooseFocus(current, [cand('game:a', 50), cand('game:b', 60)], AUTO, NOW)
        ?.key,
    ).toBe('game:a')
    // By enough and long enough.
    expect(
      chooseFocus(current, [cand('game:a', 50), cand('game:b', 65)], AUTO, NOW)
        ?.key,
    ).toBe('game:b')
    // By enough, but too soon: no flapping.
    const fresh = { ...current, since: NOW - 60_000 }
    expect(
      chooseFocus(fresh, [cand('game:a', 50), cand('game:b', 100)], AUTO, NOW)
        ?.key,
    ).toBe('game:a')
  })

  it('moves on at once when the focus is gone', () => {
    const current = { key: 'game:a', since: NOW, rank: 50 }
    expect(chooseFocus(current, [cand('game:b', 35)], AUTO, NOW)?.key).toBe(
      'game:b',
    )
  })

  it('sees an ending focus through, whatever outranks it', () => {
    const current = { key: 'game:a', since: NOW - 3_600_000, rank: 50 }
    expect(
      chooseFocus(
        current,
        [cand('game:a', 0, true), cand('game:b', 100)],
        AUTO,
        NOW,
      )?.key,
    ).toBe('game:a')
  })

  it('never picks something already ended', () => {
    expect(
      chooseFocus(
        null,
        [cand('game:a', 100), cand('game:b', 35)],
        AUTO,
        NOW,
        new Set(['game:a']),
      )?.key,
    ).toBe('game:b')
  })

  it('follows only the pinned Game or Matchup when pinned, and nothing when off', () => {
    const cands = [
      cand(gameKey('a'), 100),
      cand(gameKey('b'), 0),
      cand(fantasyKey('l1'), 20),
    ]
    expect(
      chooseFocus(
        null,
        cands,
        { ...AUTO, mode: 'game', pinnedGameId: 'b' },
        NOW,
      )?.key,
    ).toBe('game:b')
    expect(
      chooseFocus(
        null,
        cands,
        { ...AUTO, mode: 'game', pinnedGameId: 'zz' },
        NOW,
      ),
    ).toBeNull()
    expect(
      chooseFocus(
        null,
        cands,
        { ...AUTO, mode: 'fantasy', pinnedLeagueRowId: 'l1' },
        NOW,
      )?.key,
    ).toBe('fantasy:l1')
    expect(chooseFocus(null, cands, { ...AUTO, mode: 'off' }, NOW)).toBeNull()
  })
})
