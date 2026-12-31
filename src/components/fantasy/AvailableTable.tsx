/**
 * Available players as a stat table, laid out like a category Matchup's
 * Lineup (CategoryLineup): a row per Player, a column per stat under its
 * header, the Player column staying put while the stats scroll sideways.
 * A category league's columns are its Categories (per game in basketball,
 * shooting as a percentage; baseball's totals, batters and pitchers in
 * tables of their own); a points league's its Fantasy points. Tapping a
 * header sorts by it, best first, then the other way.
 */

import { useState } from 'react'
import {
  INJURY_ABBREV,
  POSITIONS,
  headshotOf,
  injuryLabel,
  injuryTone,
  nextGameLabel,
} from './format'
import type { NextGame } from '@/lib/fantasy/proSchedule'
import type { AvailablePlayer } from '@/lib/fantasy/freeAgents'
import type { StatColumn } from '@/lib/fantasy/availableView'
import type { FantasySport } from '@/lib/fantasy/sports'
import { useTimeZone } from '@/lib/time/useTimeZone'
import { sortedBy } from '@/lib/fantasy/availableView'
import { PlayerAvatar } from '@/components/brand/PlayerAvatar'
import { PlayerButton } from '@/components/players/playerSheet'
import { ScrollX } from '@/components/signal/ScrollX'
import { cn } from '@/lib/utils'

// The tables' columns and their sorting are shared with /api/v1.
export { availableTables, sortedBy } from '@/lib/fantasy/availableView'
export type { StatColumn } from '@/lib/fantasy/availableView'

const DASH = '–'

export function AvailableTable({
  sport,
  title,
  players,
  columns,
  span,
  limit,
  everyone = false,
  onMove,
}: {
  sport: FantasySport
  title: string | null
  /** Every Player the table has, sorted before `limit` shows the first. */
  players: ReadonlyArray<AvailablePlayer>
  columns: ReadonlyArray<StatColumn>
  span: 'season' | 'recent'
  limit: number
  /** Rostered Players are here too, so who's Available is said. */
  everyone?: boolean
  onMove?: (p: AvailablePlayer) => void
}) {
  const [sort, setSort] = useState<{ key: string; flipped: boolean } | null>(
    null,
  )
  const by = sort && columns.find((c) => c.key === sort.key)
  const rows = (by ? sortedBy(players, by, span, sort.flipped) : players).slice(
    0,
    limit,
  )
  return (
    <ScrollX
      label={title ?? 'Players'}
      className="rounded-card border border-border bg-surface"
    >
      <table className="w-max min-w-full border-separate border-spacing-0 text-xs tabular-nums">
        <thead>
          <tr>
            <th
              data-sticky-col=""
              className="sticky left-0 z-20 border-r border-b border-border bg-surface px-2 py-1.5 text-left text-3xs font-normal text-muted uppercase"
            >
              {title ?? 'Player'}
            </th>
            {columns.map((c) => {
              const on = sort?.key === c.key
              return (
                <th
                  key={c.key}
                  aria-sort={
                    on
                      ? Boolean(c.reverse) !== sort.flipped
                        ? 'ascending'
                        : 'descending'
                      : undefined
                  }
                  className="min-w-[2.75rem] border-b border-border p-0 text-center"
                >
                  <button
                    type="button"
                    onClick={() =>
                      setSort(
                        on
                          ? { key: c.key, flipped: !sort.flipped }
                          : { key: c.key, flipped: false },
                      )
                    }
                    className={cn(
                      'w-full px-1 py-1.5 text-3xs uppercase',
                      on ? 'font-bold text-foreground' : 'text-muted',
                    )}
                  >
                    {c.label}
                    {on && (
                      <span aria-hidden="true">
                        {sort.flipped ? ' ↑' : ' ↓'}
                      </span>
                    )}
                  </button>
                </th>
              )
            })}
          </tr>
        </thead>
        <tbody>
          {rows.map((p, i) => {
            const s = p.stats?.[span] ?? null
            // Every other row a shade off the table's, so a row reads
            // straight across; opaque, as the Player column is sticky.
            const shade = i % 2 === 1 ? 'bg-background' : 'bg-surface'
            return (
              <tr key={p.sourcePlayerId ?? p.espnId}>
                <th
                  scope="row"
                  className={cn(
                    'sticky left-0 z-10 border-r border-b border-border px-1.5 py-2 text-left font-normal sm:px-2 sm:py-2.5',
                    shade,
                  )}
                >
                  <PlayerCell
                    sport={sport}
                    p={p}
                    everyone={everyone}
                    onMove={p.rosteredBy ? undefined : onMove}
                    moves={Boolean(onMove)}
                  />
                </th>
                {columns.map((c) => {
                  const cell = c.cell(p, s)
                  return (
                    <td
                      key={c.key}
                      className={cn(
                        'border-b border-border px-1 py-2 text-center sm:py-2.5',
                        shade,
                        cell === DASH
                          ? 'text-muted/50'
                          : sort?.key === c.key
                            ? 'font-semibold'
                            : 'text-foreground/80',
                      )}
                    >
                      {cell}
                    </td>
                  )
                })}
              </tr>
            )
          })}
        </tbody>
      </table>
    </ScrollX>
  )
}

/**
 * When a Player's Team plays next, a pill under their name: live in the
 * live color, today in the accent, later quieter.
 */
function NextGamePill({ game }: { game: NextGame }) {
  const label = nextGameLabel(game, useTimeZone())
  if (!label) return null
  return (
    <span
      className={cn(
        'inline-flex flex-wrap items-center gap-x-1 justify-self-start rounded-[6px] px-1 py-1 text-3xs leading-tight font-semibold whitespace-nowrap',
        label.soon === 'now'
          ? 'bg-notice text-live'
          : label.soon === 'today'
            ? 'bg-notice text-foreground'
            : 'bg-notice text-muted',
      )}
    >
      {label.soon === 'now' && (
        <span aria-hidden="true" className="led led-pulse size-1.5" />
      )}
      {/* Short on a phone ("7:30p"), in full from sm up ("Today 7:30 PM"). */}
      <span className="sm:hidden">{label.short}</span>
      <span className="hidden sm:inline">{label.when}</span>
      {label.versus && (
        <span className="font-normal opacity-80">{label.versus}</span>
      )}
    </span>
  )
}

/** "Rostered · Dunk Dynasty", or "Yours · …" for the Viewer's own. */
function RosteredBy({
  by,
}: {
  by: NonNullable<AvailablePlayer['rosteredBy']>
}) {
  const said = [by.mine ? 'Yours' : 'Rostered', by.team]
    .filter(Boolean)
    .join(' · ')
  return (
    <span
      title={said}
      className={cn(
        'line-clamp-2 text-3xs leading-tight font-semibold wrap-anywhere',
        by.mine ? 'text-foreground' : 'text-muted',
      )}
    >
      {said}
    </span>
  )
}

/**
 * The Player column: avatar and name (opening their page), injury and
 * waivers marked, position and Team under it, whose they are, and Add or
 * Claim (a shade deeper).
 */
function PlayerCell({
  sport,
  p,
  everyone,
  moves,
  onMove,
}: {
  sport: FantasySport
  p: AvailablePlayer
  everyone: boolean
  /** Roster moves are on: an Available Player's key says so. */
  moves: boolean
  onMove?: (p: AvailablePlayer) => void
}) {
  const position =
    p.positionId === null ? null : (POSITIONS[sport][p.positionId] ?? null)
  const injury = p.injury
    ? (INJURY_ABBREV[p.injury] ?? p.injury.slice(0, 4))
    : null
  return (
    <span className="grid w-[11.25rem] grid-cols-[minmax(0,1fr)_auto] items-center gap-1 sm:w-[14rem]">
      <PlayerButton
        playerId={p.playerId}
        className="col-span-2 flex w-full items-center gap-2 sm:gap-2.5"
      >
        <PlayerAvatar
          name={p.name}
          headshotUrl={headshotOf(sport, p)}
          team={
            p.teamLogo
              ? { abbreviation: p.teamAbbrev ?? '', logoUrl: p.teamLogo }
              : null
          }
          size={40}
          // Smaller on a phone, where the stats need the width; the logo
          // badge keeps its size, so the Team still reads.
          className="size-8! sm:size-10!"
        />
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="flex items-center gap-1">
            <span className="text-[12px] leading-tight font-semibold wrap-anywhere sm:text-[13px]">
              {p.name}
            </span>
            {injury && (
              <span
                title={injuryLabel(p.injury!)}
                className={cn(
                  'shrink-0 text-3xs font-bold',
                  injuryTone(p.injury) === 'yellow'
                    ? 'text-warning'
                    : 'text-negative',
                )}
              >
                {injury}
              </span>
            )}
          </span>
          <span className="block text-3xs leading-tight text-muted">
            {/* With moves on, the Claim button says it. */}
            {[
              position,
              p.teamAbbrev,
              moves || p.rosteredBy
                ? null
                : p.waivers
                  ? 'Waivers'
                  : everyone
                    ? 'Available'
                    : null,
            ]
              .filter(Boolean)
              .join(' · ')}
          </span>
          {p.rosteredBy && <RosteredBy by={p.rosteredBy} />}
        </span>
      </PlayerButton>
      {p.nextGame && <NextGamePill game={p.nextGame} />}
      {onMove && (
        <button
          type="button"
          onClick={() => onMove(p)}
          aria-label={`${p.waivers ? 'Claim' : 'Add'} ${p.name}`}
          className={cn(
            'col-start-2 inline-flex h-8 items-center rounded-[8px] px-2 text-3xs font-bold uppercase',
            // A claim a shade deeper than an add: recessed, not raised.
            p.waivers ? 'well' : 'key',
          )}
        >
          {p.waivers ? 'Claim' : 'Add'}
        </button>
      )}
    </span>
  )
}
