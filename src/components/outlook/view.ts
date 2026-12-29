/**
 * The Games tab's two views (CONTEXT.md, "Feed" and "Need"), what they're
 * called, and the one last chosen on this device. The names are only here:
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

const KEY = 'sportsline:games-view'

function read(): GamesView {
  try {
    return localStorage.getItem(KEY) === 'need' ? 'need' : 'feed'
  } catch {
    return 'feed'
  }
}

/** The view last chosen here; Feed the first time. */
export function useGamesView(): [GamesView, (next: GamesView) => void] {
  const view = useDeviceValue<GamesView>(read, 'feed')
  const set = useCallback((next: GamesView) => {
    try {
      localStorage.setItem(KEY, next)
    } catch {
      // Private mode: it stays on Feed.
    }
    notifyDeviceValue()
  }, [])
  return [view, set]
}
