/**
 * The Games tab's two views (CONTEXT.md, "Feed" and "Need") and Feed's own
 * filter, what they're called, and what was last chosen on this device. The names are only here:
 * in code and the API the second is the Outlook.
 */

import { useCallback } from 'react'
import { notifyDeviceValue, useDeviceValue } from '@/lib/useDeviceValue'

export type GamesView = 'feed' | 'need'

export const VIEW_LABEL: Record<GamesView, string> = {
  feed: 'Feed',
  need: 'Need',
}

/** Which of Feed's plays: every one, or those that move the Viewer's stakes. */
export const PLAYS_LABEL = { all: 'All', mine: 'Mine' }

/** A Game's own page: what it needs, then its plays. */
export const GAME_TABS: ReadonlyArray<readonly [GamesView, string]> = [
  ['need', VIEW_LABEL.need],
  ['feed', 'Plays'],
]

const VIEW_KEY = 'sportsline:games-view'
const PLAYS_KEY = 'sportsline:games-plays'

function read(key: string): string | null {
  try {
    return localStorage.getItem(key)
  } catch {
    return null
  }
}

function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value)
  } catch {
    // Private mode: it stays as it opens.
  }
  notifyDeviceValue()
}

const readView = (): GamesView => (read(VIEW_KEY) === 'need' ? 'need' : 'feed')
const readMine = () => read(PLAYS_KEY) === 'mine'

/** The view last chosen here; Feed the first time. */
export function useGamesView(): [GamesView, (next: GamesView) => void] {
  const view = useDeviceValue<GamesView>(readView, 'feed')
  const set = useCallback((next: GamesView) => write(VIEW_KEY, next), [])
  return [view, set]
}

/** Feed shows only Mine, as last chosen here; All the first time. */
export function useGamesMine(): [boolean, (next: boolean) => void] {
  const mine = useDeviceValue<boolean>(readMine, false)
  const set = useCallback(
    (next: boolean) => write(PLAYS_KEY, next ? 'mine' : 'all'),
    [],
  )
  return [mine, set]
}
