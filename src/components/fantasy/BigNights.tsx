/**
 * Big night, available (CONTEXT.md, "Big night"): an Available player
 * having one, under the Matchup, with what they've done over their normal
 * and + to add or claim them (the Roster move sheet, which sends nothing
 * until it's confirmed). Nothing at all when nobody is.
 */

import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { MoveSheet } from './MoveSheet'
import { POSITIONS, headshotOf } from './format'
import type { BigNightView } from '@/lib/fantasy/bigNightRead'
import { Sheet } from '@/components/chat/Sheet'
import { InlineError } from '@/components/layout/RouteStates'
import { RowsSkeleton } from '@/components/layout/Skeleton'
import { PlayerAvatar } from '@/components/brand/PlayerAvatar'
import { SectionLabel } from '@/components/signal/Section'
import { PlayerButton } from '@/components/players/playerSheet'
import { bigNightsQuery, moveOptionsQuery } from '@/lib/fantasy/queries'
import {
  useDismissBigNight,
  useFantasy,
  useFantasyConnected,
} from '@/lib/fantasy/useFantasy'

export function BigNights() {
  const { connected } = useFantasyConnected()
  const nights = useQuery({ ...bigNightsQuery(), enabled: connected })
  const leagues = useFantasy().data ?? []
  const dismiss = useDismissBigNight()
  const [adding, setAdding] = useState<BigNightView | null>(null)
  // A read that's failing is an old one: ESPN may have said otherwise.
  const cards = nights.isError ? [] : (nights.data ?? [])
  const nameLeague = leagues.filter((l) => l.enabled).length > 1
  return (
    <>
      {cards.length > 0 && (
        <section aria-label="Big night, available" className="mb-4">
          <SectionLabel title="Big night, available" />
          <ul className="flex flex-col gap-2">
            {cards.map((c) => (
              <BigNightCard
                key={c.id}
                night={c}
                nameLeague={nameLeague}
                onAdd={() => setAdding(c)}
                onDismiss={() => dismiss.mutate(c.id)}
              />
            ))}
          </ul>
        </section>
      )}
      {adding && (
        <AddSheet
          night={adding}
          // Still on a card, or somebody has them now.
          taken={nights.isSuccess && !cards.some((c) => c.id === adding.id)}
          onClose={() => setAdding(null)}
        />
      )}
    </>
  )
}

export function BigNightCard({
  night: { player, game, figures, sport, leagueName },
  nameLeague,
  onAdd,
  onDismiss,
}: {
  night: BigNightView
  nameLeague: boolean
  onAdd: () => void
  onDismiss: () => void
}) {
  const live = game.status === 'live' || game.status === 'delayed'
  const clock = live ? (game.situation?.segmentLabel ?? 'Live') : 'Final'
  const position =
    player.positionId === null ? null : POSITIONS[sport][player.positionId]
  return (
    <li className="panel overflow-hidden rounded-card bg-surface">
      <div className="flex items-center gap-3 p-3.5">
        <PlayerAvatar
          name={player.name}
          headshotUrl={headshotOf(sport, player)}
          size={36}
        />
        <div className="min-w-0 flex-1">
          <PlayerButton
            playerId={player.playerId}
            className="block max-w-full truncate text-sm font-semibold"
          >
            {player.name}
          </PlayerButton>
          <p className="flex flex-wrap gap-x-1.5 text-xs text-muted tabular-nums">
            <span>
              {position && `${position} · `}
              {game.awayTeam.abbreviation} {game.score.away}–{game.score.home}{' '}
              {game.homeTeam.abbreviation}
            </span>
            <span className={live ? 'text-live' : undefined}>{clock}</span>
          </p>
          {(nameLeague || player.waivers) && (
            <p className="truncate text-xs text-muted">
              {[nameLeague && leagueName, player.waivers && 'Waivers']
                .filter(Boolean)
                .join(' · ')}
            </p>
          )}
        </div>
        <button
          type="button"
          onClick={onDismiss}
          aria-label={`Hide ${player.name} for a week`}
          className="flex size-11 shrink-0 items-center justify-center text-muted hover:text-foreground"
        >
          <span aria-hidden="true">✕</span>
        </button>
        <button
          type="button"
          onClick={onAdd}
          aria-label={`${player.waivers ? 'Claim' : 'Add'} ${player.name}`}
          className="flex size-11 shrink-0 items-center justify-center rounded-full bg-positive/20 text-xl font-bold text-positive"
        >
          <span aria-hidden="true">+</span>
        </button>
      </div>
      <dl className="well grid grid-cols-3 gap-2 rounded-none px-3.5 py-2.5">
        {figures.map((f) => (
          <div key={f.label} className="min-w-0">
            <dt className="truncate text-3xs text-muted uppercase">
              {f.label}
            </dt>
            <dd className="text-lg leading-tight font-bold tabular-nums">
              {f.value}
              <span className="block truncate text-xs font-normal text-muted">
                {f.normal}
              </span>
            </dd>
          </div>
        ))}
      </dl>
    </li>
  )
}

/** The Roster move sheet, once the league's options are read. */
function AddSheet({
  night: { leagueId, sport, player },
  taken,
  onClose,
}: {
  night: BigNightView
  taken: boolean
  onClose: () => void
}) {
  const options = useQuery({
    ...moveOptionsQuery(leagueId),
    staleTime: 0,
  })
  if (!options.data)
    return (
      <Sheet
        title={player.waivers ? 'Waiver claim' : 'Add player'}
        onClose={onClose}
      >
        {options.isError ? (
          <InlineError
            what="your roster"
            error={options.error}
            onRetry={() => options.refetch()}
          />
        ) : (
          <RowsSkeleton rows={5} label="Loading your roster" />
        )}
      </Sheet>
    )
  // Roster moves turned off since the card was read: it's going too.
  if (!options.data.enabled) return null
  return (
    <MoveSheet
      leagueId={leagueId}
      sport={sport}
      options={options.data}
      intent={{ kind: player.waivers ? 'claim' : 'add', player }}
      taken={taken}
      onClose={onClose}
    />
  )
}
