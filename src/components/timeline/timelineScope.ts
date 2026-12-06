/**
 * What a Timeline covers (CONTEXT.md, "Scope"): the remembered Scope, and
 * which Games belong on the score cards. What one selected Prediction or
 * Matchup covers is the server's (`scope=prediction:<id>`, coverScope).
 * Pure, apart from the remembered Scope's storage.
 */

import type { OptIn, Scope } from '@/lib/model/scope'
import type { Follow, GameSummary } from '@/lib/model/timeline'
import type { League } from '@/lib/model/types'
import { parseScope } from '@/lib/model/scope'
import { notifyDeviceValue } from '@/lib/useDeviceValue'
import { isCollege } from '@/lib/model/types'
import { followsGame } from '@/lib/model/timeline'

export { followsGame } from '@/lib/model/timeline'

const SCOPE_KEY = 'sportsline:scope'

/** The Scope last chosen on this device, if any (and still a Scope). */
export function readStoredScope(): Scope | undefined {
  try {
    return parseScope(localStorage.getItem(SCOPE_KEY))
  } catch {
    return undefined
  }
}

export function storeScope(scope: Scope): void {
  try {
    if (localStorage.getItem(SCOPE_KEY) === scope) return
    localStorage.setItem(SCOPE_KEY, scope)
    // The nav reads it too (useCurrentScope), for an address without one.
    notifyDeviceValue()
  } catch {
    // Private mode: the Scope just isn't remembered.
  }
}

/** Does this Game belong on the score cards for the Scope? */
export function inScope(
  game: GameSummary,
  scope: Scope,
  viewerFollows: ReadonlyArray<Follow>,
  items: ReadonlyArray<{ gameId: string }>,
  leagues: ReadonlyArray<League>,
  predictionGames: ReadonlyArray<string>,
  /** The college Games and Teams the Viewer opted into. */
  optIns: ReadonlyArray<OptIn> = [],
): boolean {
  // A college Game only when opted into (CONTEXT.md, "Opt-in").
  const leagueGame = (league: League) =>
    game.league === league &&
    (!isCollege(league) ||
      followsGame(
        game,
        optIns.map((o) => o.follow),
      ))
  if (scope === 'all') return leagues.some(leagueGame)
  if (scope === 'predictions') return predictionGames.includes(game.id)
  // Fantasy: the Games the Starters' plays came from.
  if (scope === 'fantasy') return items.some((i) => i.gameId === game.id)
  if (scope !== 'following') return leagueGame(scope)
  // Player Follows can't be judged from the Game alone: include any Game
  // that has Plays on this Timeline.
  return (
    followsGame(game, viewerFollows) || items.some((i) => i.gameId === game.id)
  )
}
