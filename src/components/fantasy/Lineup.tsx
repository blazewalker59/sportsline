/**
 * Both Lineups slot by slot, each side a Player cell laid out as dreamteam
 * lays out football: name and figure, position · team · injury, and the
 * Player's Game as a strip.
 */

import { useState } from 'react'
import { Breakdown } from './Breakdown'
import {
  INJURY_ABBREV,
  POSITIONS,
  POSITION_COLOR,
  SLOT_TONES,
  headshotOf,
  injuryLabel,
  injuryTone,
  playerFigure,
  pts,
  shortName,
} from './format'
import { gameState, stateTeam } from './gameState'
import type { GameState } from './gameState'
import type { FantasyLeagueView } from '@/lib/fantasy/server'
import type { LineupPlayer } from '@/lib/fantasy/matchup'
import type { GameSummary } from '@/lib/model/timeline'
import { useTimeZone } from '@/lib/time/useTimeZone'
import { PlayerAvatar } from '@/components/brand/PlayerAvatar'
import { TeamLogo } from '@/components/brand/TeamMark'
import { TeamPip } from '@/components/brand/TeamPip'
import { teamNameStyle } from '@/lib/brand/subject'
import { fieldFill } from '@/lib/timeline/chat'
import { Num } from '@/components/signal/Num'
import { PlayerButton } from '@/components/players/playerSheet'
import { cn } from '@/lib/utils'

/**
 * One side of a Lineup row (dreamteam's football layout): name and figure
 * abreast on the top line, position · team · injury under the name, the
 * projection under the figure, and the Game as a strip across the bottom.
 * On the field shows as an edge bar and tint, not a label.
 */
function PlayerCell({
  sport,
  player,
  align,
  games,
  open,
  onToggle,
  byes = false,
}: {
  sport: FantasyLeagueView['sport']
  player: LineupPlayer | undefined
  align: 'left' | 'right'
  games: ReadonlyArray<GameSummary>
  open: boolean
  onToggle: () => void
  byes?: boolean
}) {
  const timeZone = useTimeZone()
  if (!player) return <div className="min-h-14" />
  const right = align === 'right'
  const state = gameState(player, games, timeZone)
  const position = player.positionId
    ? POSITIONS[sport][player.positionId]
    : undefined
  const injury = player.injury
    ? (INJURY_ABBREV[player.injury] ?? player.injury.slice(0, 4))
    : null
  const tone = injuryTone(player.injury)
  // A Starter whose Game is on now: lit. Not played yet: muted.
  const inPlay = player.starter && state?.live === true
  const unplayed =
    player.dayLine == null
      ? state?.upcoming === true || (!state && !player.points)
      : state?.upcoming === true
  // Their own team's colors, from their Game: the name in its ink.
  const team = state ? stateTeam(state) : null
  const ink = teamNameStyle(
    team?.colors,
    state?.onField ? fieldFill(Boolean(state.redZone)) : undefined,
  )
  const short = sport === 'basketball' ? player.name : shortName(player)
  const name = (
    <span
      title={player.name}
      style={ink}
      className={cn(
        'block leading-tight font-semibold',
        sport === 'basketball' ? 'wrap-anywhere' : 'truncate',
        ink && 'team-name',
        short.length > 14
          ? 'text-3xs tracking-tight'
          : short.length > 11
            ? 'text-[12px] tracking-tight'
            : 'text-[12.5px]',
      )}
    >
      {short}
    </span>
  )
  return (
    <div
      data-in-play={inPlay ? '' : undefined}
      className={cn(
        'flex min-w-0 flex-col gap-1 rounded-control px-1 py-1.5',
        state?.onField && 'field-state',
        state?.onField && right && 'field-state--right',
        state?.redZone && 'field-state--red-zone',
      )}
      aria-label={
        state?.onField
          ? `${player.name}: ${state.redZone ? 'in the red zone' : sport === 'basketball' ? 'on the court' : 'on the field'}`
          : undefined
      }
    >
      <div
        className={cn('flex items-start gap-1', right && 'flex-row-reverse')}
      >
        <Avatar sport={sport} player={player} />
        <div className={cn('min-w-0 flex-1', right && 'text-right')}>
          {player.playerId ? (
            <PlayerButton
              playerId={player.playerId}
              className={cn('w-full', right && 'text-right')}
            >
              {name}
            </PlayerButton>
          ) : (
            name
          )}
          <span
            className={cn(
              'mt-0.5 flex flex-wrap items-center gap-x-1 text-3xs leading-tight font-medium',
              right && 'justify-end',
            )}
          >
            {position && (
              <span
                className={cn(
                  'font-bold',
                  POSITION_COLOR[position] ?? 'text-muted',
                )}
              >
                {position}
              </span>
            )}
            {position && player.teamAbbrev && (
              <span className="text-muted/60" aria-hidden="true">
                ·
              </span>
            )}
            {player.teamAbbrev && (
              <span className="flex items-center gap-0.5 text-muted">
                <TeamPip colors={team?.colors} className="size-1.5" />
                {player.teamAbbrev}
              </span>
            )}
            {injury && (
              <span
                className={cn(
                  'font-bold',
                  tone === 'yellow' ? 'text-warning' : 'text-negative',
                )}
                title={injuryLabel(player.injury!)}
              >
                {injury}
              </span>
            )}
          </span>
        </div>
        <button
          type="button"
          onClick={onToggle}
          aria-expanded={open}
          aria-label={
            player.dayLine == null
              ? `${shortName(player)}: ${pts(player.points)} points. Show breakdown`
              : `${shortName(player)}: today's line`
          }
          className={cn(
            'flex shrink-0 flex-col gap-1 rounded-control px-0.5 py-0.5 tabular-nums transition-colors',
            right ? 'items-start' : 'items-end',
            open ? 'bg-notice' : 'hover:bg-notice',
          )}
        >
          <span
            className={cn(
              'flex items-center gap-1.5',
              right && 'flex-row-reverse',
            )}
          >
            {inPlay && (
              <span
                className="led"
                role="img"
                aria-label="In play"
                data-led=""
              />
            )}
            <Num
              className={cn('text-[18px]', unplayed && 'text-muted opacity-60')}
            >
              {playerFigure(player)}
            </Num>
          </span>
          {player.dayLine == null && player.projected !== null && (
            <span className="text-3xs leading-tight text-muted">
              {pts(player.projected)}
            </span>
          )}
        </button>
      </div>
      {state ? (
        <GameStrip player={player} state={state} />
      ) : (
        byes &&
        (player.teamId || player.teamAbbrev) && (
          <span className="well block rounded-control px-1.5 py-1 text-center text-3xs leading-none text-muted uppercase">
            Bye week
          </span>
        )
      )}
    </div>
  )
}

/**
 * The Player's Game across the bottom of their cell: their team and score,
 * the opponent's, and its state; quieter before kickoff, warm while live.
 */
function GameStrip({
  player,
  state,
}: {
  player: LineupPlayer
  state: GameState
}) {
  const g = state.game
  const ours = state.home ? g.homeTeam : g.awayTeam
  const theirs = state.home ? g.awayTeam : g.homeTeam
  const ourScore = state.home ? g.score.home : g.score.away
  const theirScore = state.home ? g.score.away : g.score.home
  const started = !state.upcoming
  return (
    <span
      className={cn(
        'well @container block rounded-control px-1.5 py-1 tabular-nums',
        state.upcoming && 'opacity-80',
      )}
    >
      <span className="grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center gap-1 text-3xs leading-none font-semibold">
        <span className="flex min-w-0 items-center gap-1">
          <TeamLogo team={ours} size={13} className="@max-[10rem]:hidden" />
          <span>{player.teamAbbrev ?? ours.abbreviation}</span>
          {started && <span>{ourScore}</span>}
        </span>
        <span className="text-muted" aria-hidden="true">
          {started ? '-' : state.home ? 'vs' : '@'}
        </span>
        <span className="flex min-w-0 items-center justify-end gap-1">
          {started && <span>{theirScore}</span>}
          <span>{theirs.abbreviation}</span>
          <TeamLogo team={theirs} size={13} className="@max-[10rem]:hidden" />
        </span>
      </span>
      <span
        className={cn(
          'mt-1 flex items-center justify-center gap-1 text-center text-3xs leading-none uppercase',
          state.live ? 'text-in-play' : 'text-muted',
        )}
      >
        {state.live && (
          <span aria-hidden="true" className="led led-pulse size-1.5" />
        )}
        {state.status}
      </span>
    </span>
  )
}

function Avatar({
  sport,
  player,
}: {
  sport: FantasyLeagueView['sport']
  player: LineupPlayer
}) {
  // Injury reads as its letter (Q, O) on the meta line, not a dot here.
  return (
    <PlayerAvatar
      name={player.name}
      headshotUrl={headshotOf(sport, player)}
      size={22}
    />
  )
}

/**
 * Both Lineups slot by slot: the Viewer's Player left, their opponent's
 * right, the slot as a small chip on the top line between them.
 */
export function LineupRows({
  sport,
  mine,
  theirs,
  games,
  byes = false,
}: {
  sport: FantasyLeagueView['sport']
  mine: Array<LineupPlayer>
  theirs: Array<LineupPlayer>
  games: ReadonlyArray<GameSummary>
  /** The week's Games are all here: a Team without one is on a bye. */
  byes?: boolean
}) {
  const [open, setOpen] = useState<string | null>(null)
  const rows = Math.max(mine.length, theirs.length)
  return (
    <ul className="divide-y divide-border rounded-card border border-border bg-surface px-1">
      {Array.from({ length: rows }, (_, i) => {
        const slot = (mine[i] ?? theirs[i])?.slot ?? ''
        const toggle = (side: 'm' | 't') => () =>
          setOpen((o) => (o === `${side}${i}` ? null : `${side}${i}`))
        const expanded =
          open === `m${i}` ? mine[i] : open === `t${i}` ? theirs[i] : undefined
        return (
          <li key={i}>
            <div className="grid grid-cols-[minmax(0,1fr)_2.5rem_minmax(0,1fr)] items-start gap-x-0.5 px-0.5 py-1">
              <PlayerCell
                sport={sport}
                player={mine[i]}
                align="left"
                games={games}
                byes={byes}
                open={open === `m${i}`}
                onToggle={toggle('m')}
              />
              <span
                className={cn(
                  'mt-2 flex h-6 items-center justify-center rounded-[6px] px-0.5 text-3xs leading-none font-bold tracking-tight! whitespace-nowrap uppercase',
                  SLOT_TONES[slot] ?? 'bg-notice text-muted',
                )}
              >
                {slot === 'Bench' ? 'BN' : slot}
              </span>
              <PlayerCell
                sport={sport}
                player={theirs[i]}
                align="right"
                games={games}
                byes={byes}
                open={open === `t${i}`}
                onToggle={toggle('t')}
              />
            </div>
            {expanded && <Breakdown sport={sport} player={expanded} />}
          </li>
        )
      })}
    </ul>
  )
}
