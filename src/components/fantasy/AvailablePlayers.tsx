/**
 * A Fantasy league's Players: everyone, each rostered one marked with the
 * Fantasy team that has them, or only the Available ones (CONTEXT.md,
 * "Available players"); searched by name or Team, narrowed to a position, in a stat table
 * (AvailableTable) of their stats this season or ESPN's last 15 days and
 * what says they're worth a look (ESPN: how rostered, and the week's
 * move; Sleeper: this week's projection), waiver Players marked; with
 * roster moves on, each Available one Add or Claim.
 */

import { useState } from 'react'
import { Picker } from './Picker'
import { AvailableTable, availableTables } from './AvailableTable'
import type {
  AvailablePlayers as Available,
  AvailablePlayer,
} from '@/lib/fantasy/freeAgents'
import type { FantasySport } from '@/lib/fantasy/sports'
import { searchAvailable } from '@/lib/fantasy/freeAgents'
import { AVAILABLE_PAGE, availablePositions } from '@/lib/fantasy/availableView'

/** How many rows show at a time; the rest one tap away. */
export const SHOWN = AVAILABLE_PAGE

export { availablePositions }

export function AvailablePlayers({
  sport,
  available,
  position: first = 'All',
  onMove,
}: {
  sport: FantasySport
  available: Available
  /** Shown first, if there are any there; only the Available ones. */
  position?: string
  /** Add or claim a Player, when roster moves are on (docs/adr/0010). */
  onMove?: (p: AvailablePlayer) => void
}) {
  const [query, setQuery] = useState('')
  const [position, setPosition] = useState(first)
  const [shown, setShown] = useState(SHOWN)
  // Filling a place in the Lineup starts from who can be picked up.
  const [who, setWho] = useState<'all' | 'available'>(
    first === 'All' ? 'all' : 'available',
  )
  const [span, setSpan] = useState<'season' | 'recent'>('season')
  const pool =
    who === 'all'
      ? available.players
      : available.players.filter((p) => !p.rosteredBy)
  const groups = availablePositions(sport, available.players)
  const chosen = groups.find((g) => g.label === position)
  const found = searchAvailable(pool, query, chosen?.ids ?? null)
  const tables = availableTables(sport, available, found)
  // Each table shows its first `shown`; what's left across them all.
  const more = tables.reduce(
    (n, t) => n + Math.max(0, t.players.length - shown),
    0,
  )
  return (
    <section className="flex flex-col gap-2">
      <div className="flex flex-col gap-1">
        <input
          type="search"
          value={query}
          onChange={(e) => {
            setQuery(e.target.value)
            setShown(SHOWN)
          }}
          placeholder="Search players or teams"
          aria-label="Search players"
          className="well min-h-10 rounded-control px-3 text-sm placeholder:text-muted"
        />
        <div className="flex items-center gap-1.5 pt-1">
          <span className="mr-auto pl-1 text-3xs text-muted tabular-nums uppercase">
            {found.length} {found.length === 1 ? 'player' : 'players'}
          </span>
          <Picker
            label="Which players"
            options={[
              { key: 'all', label: 'Everyone' },
              { key: 'available', label: 'Available' },
            ]}
            value={who}
            onChange={(key) => {
              setWho(key)
              setShown(SHOWN)
            }}
          />
          {groups.length > 1 && (
            <Picker
              label="Position"
              options={[
                { key: 'All', label: 'All positions' },
                ...groups.map((g) => ({ key: g.label, label: g.label })),
              ]}
              value={chosen ? position : 'All'}
              onChange={(key) => {
                setPosition(key)
                setShown(SHOWN)
              }}
            />
          )}
          {available.recentLabel && (
            <Picker
              label="Stats over"
              options={[
                { key: 'season', label: 'Season' },
                { key: 'recent', label: available.recentLabel },
              ]}
              value={span}
              onChange={setSpan}
            />
          )}
        </div>
      </div>
      {who === 'all' && available.rosteredMissing && (
        <p role="status" className="px-1 text-2xs text-muted">
          Couldn’t read who’s rostered, so only available players are here.
        </p>
      )}
      {found.length === 0 ? (
        <p className="well rounded-card px-4 py-6 text-center text-3xs text-muted uppercase">
          {pool.length === 0
            ? 'No available players right now.'
            : who === 'all' && !available.rosteredMissing
              ? 'No player matches that.'
              : 'No available player matches that.'}
        </p>
      ) : (
        tables.map((t) => (
          <section key={t.title ?? 'players'} className="flex flex-col gap-1">
            <AvailableTable
              sport={sport}
              title={t.title}
              players={t.players}
              columns={t.columns}
              span={span}
              limit={shown}
              everyone={who === 'all'}
              onMove={onMove}
            />
          </section>
        ))
      )}
      {more > 0 && (
        <button
          type="button"
          onClick={() => setShown((n) => n + SHOWN)}
          className="key inline-flex h-10 items-center justify-center rounded-control text-3xs font-bold uppercase"
        >
          Show more ({more})
        </button>
      )}
    </section>
  )
}
