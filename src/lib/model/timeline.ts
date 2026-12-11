/**
 * Timeline items as stored and as Viewers receive them, and the rules that
 * decide which items a Viewer's Follows cover (CONTEXT.md, "Follow",
 * "Timeline"). Ids here are Sportsline ids, never Source ids.
 */

import { LEAGUES, isCollege } from './types'
import type { z } from 'zod'
import type {
  gameSummarySchema,
  teamRefSchema,
  timelineEventSchema,
  timelineItemSchema,
  timelinePlayerSchema,
} from '@/lib/api/schemas'
import type { League } from './types'

export type TimelinePlayer = z.output<typeof timelinePlayerSchema>

/** How a Team is shown wherever it appears: logo plus abbreviation. */
export type TeamRef = z.output<typeof teamRefSchema>

export type TimelineItem = z.output<typeof timelineItemSchema>

/** An item before the server adds how the web presents it (headline, summary). */
export type ItemFacts = Omit<TimelineItem, 'headline' | 'summary'>

/** League-specific Play Detail, as it leaves the server (with its `league`). */
export type PlayDetail = NonNullable<TimelineItem['detail']>

/** League-specific Situation detail, as it leaves the server. */
export type SituationDetail = NonNullable<GameSummary['situation']>['detail']

export type Follow =
  | { kind: 'league'; league: League }
  | { kind: 'team'; teamId: string }
  | { kind: 'player'; playerId: string }
  /**
   * One Game, as a Prediction depends on it (the Predictions Scope, and a
   * college Game the Viewer opted into).
   */
  | { kind: 'game'; gameId: string }
  /**
   * The Starters, either side, in the Viewer's Fantasy Matchups (the
   * Fantasy Scope). The ids route live plays; the server reads the
   * Viewer's own Starters rather than trusting (or binding) the list.
   */
  | { kind: 'fantasy'; playerIds: ReadonlyArray<string> }

/** A Follow a Viewer can save (CONTEXT.md, "Follow"). */
export type ViewerFollow = Exclude<
  Follow,
  { kind: 'game' } | { kind: 'fantasy' }
>

export interface TimelineFilter {
  follows: Array<Follow>
  /** Narrow to one Game (CONTEXT.md: pinning a Game is a filter, not a Follow). */
  gameId?: string
  /** Show Routine Plays even for League Follows. */
  includeRoutine?: boolean
}

/** What a Viewer's socket receives as the Timeline changes. */
export type TimelineEvent = z.output<typeof timelineEventSchema>

export type GameSummary = z.output<typeof gameSummarySchema>

/**
 * Does this item belong on a Timeline with these Follows?
 *
 * A Team Follow covers every item in that Team's Games; a Player Follow only
 * Plays naming that player; a League Follow every item in the League, but
 * Routine Plays only when asked for. Game Milestones show for every Follow
 * that covers their Game.
 */
export function matchesFilter(
  item: TimelineItem,
  filter: TimelineFilter,
): boolean {
  if (filter.gameId) return item.gameId === filter.gameId
  return filter.follows.some((follow) => {
    switch (follow.kind) {
      case 'team':
        return (
          item.awayTeam.id === follow.teamId ||
          item.homeTeam.id === follow.teamId
        )
      case 'player':
        return (
          item.kind !== 'milestone' &&
          item.players.some((p) => p.id === follow.playerId)
        )
      case 'league':
        if (item.league !== follow.league) return false
        return (
          item.kind !== 'play' ||
          item.significance !== 'routine' ||
          Boolean(filter.includeRoutine)
        )
      case 'fantasy':
        return (
          item.kind !== 'milestone' &&
          item.players.some((p) => follow.playerIds.includes(p.id))
        )
      case 'game':
        if (item.gameId !== follow.gameId) return false
        return (
          item.kind !== 'play' ||
          item.significance !== 'routine' ||
          Boolean(filter.includeRoutine)
        )
    }
  })
}

/** `league:mlb,team:tm_x,player:pl_y,game:gm_z` ↔ Follows (URL and socket form). */
export function followsToParam(follows: ReadonlyArray<Follow>): string {
  return follows
    .map((f) =>
      f.kind === 'league'
        ? `league:${f.league}`
        : f.kind === 'team'
          ? `team:${f.teamId}`
          : f.kind === 'player'
            ? `player:${f.playerId}`
            : f.kind === 'game'
              ? `game:${f.gameId}`
              : `fantasy:${f.playerIds.join('|')}`,
    )
    .join(',')
}

export function followsFromParam(
  param: string | null | undefined,
): Array<Follow> {
  if (!param) return []
  return param.split(',').flatMap((part): Array<Follow> => {
    const [kind, value = ''] = part.split(':')
    if (!value && kind !== 'fantasy') return []
    if (
      kind === 'league' &&
      (LEAGUES as ReadonlyArray<string>).includes(value)
    ) {
      return [{ kind: 'league', league: value as League }]
    }
    if (kind === 'team' && /^tm_\w+$/.test(value))
      return [{ kind: 'team', teamId: value }]
    if (kind === 'player' && /^pl_\w+$/.test(value))
      return [{ kind: 'player', playerId: value }]
    if (kind === 'fantasy')
      return [
        {
          kind: 'fantasy',
          playerIds: value.split('|').filter((id) => /^pl_\w+$/.test(id)),
        },
      ]
    if (kind === 'game' && /^gm_\w+$/.test(value))
      return [{ kind: 'game', gameId: value }]
    return []
  })
}

/**
 * Every League but the college ones (Scoring and Notable only by default):
 * a college Game is followed only when the Viewer opts into it.
 */
export const DEFAULT_FOLLOWS: ReadonlyArray<Follow> = LEAGUES.filter(
  (league) => !isCollege(league),
).map((league) => ({ kind: 'league' as const, league }))

/**
 * Does a socket (or a catch-up) with this filter get this event? An item's
 * upsert when the filter covers the item; a Game's update when it covers
 * the Game; every removal (but one Game's filter: that Game's only).
 */
export function coversEvent(
  event: TimelineEvent,
  filter: TimelineFilter,
): boolean {
  switch (event.type) {
    case 'upsert':
      return matchesFilter(event.item, filter)
    case 'game':
      return gameCovered(event.game, filter)
    case 'remove':
      return !filter.gameId || event.gameId === filter.gameId
  }
}

/**
 * Does a socket's filter cover this Game's scoreboard? The Games its Team,
 * League and Game Follows cover (the Timeline's socket asks for every
 * League, so its games strip sees every Game). Player and Fantasy Follows
 * name no Game, yet their Timeline shows the Games their Plays come from
 * (the Fantasy Scope's board, a Matchup's, Following by Player): which
 * those are can't be told from the Game, so they get every scoreboard.
 * Without them those boards froze while the socket stayed live.
 */
function gameCovered(game: GameSummary, filter: TimelineFilter): boolean {
  if (filter.gameId) return game.id === filter.gameId
  return filter.follows.some((follow) => {
    switch (follow.kind) {
      case 'team':
        return (
          game.awayTeam.id === follow.teamId ||
          game.homeTeam.id === follow.teamId
        )
      case 'league':
        return game.league === follow.league
      case 'game':
        return game.id === follow.gameId
      case 'player':
      case 'fantasy':
        return true
    }
  })
}

/**
 * Is this Game one these Follows cover as a whole (a League, either
 * Team, or the Game itself)? Player Follows can't say from the Game alone.
 */
export function followsGame(
  game: GameSummary,
  follows: ReadonlyArray<Follow>,
): boolean {
  return follows.some((f) =>
    f.kind === 'league'
      ? f.league === game.league
      : f.kind === 'team'
        ? f.teamId === game.awayTeam.id || f.teamId === game.homeTeam.id
        : f.kind === 'game'
          ? f.gameId === game.id
          : false,
  )
}
