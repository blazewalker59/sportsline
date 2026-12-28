/**
 * A League's Standings (CONTEXT.md, "Standings"): by conference, with a
 * line where the playoffs would cut off today, by division and overall; a
 * college League's conferences one at a time, and its Top 25. Opened from
 * a League's hero on the Timeline, or from a Team, whose conference then
 * comes first with it marked. Every Team links to its page.
 */

import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { Fragment, useState } from 'react'
import type { League } from '@/lib/model/types'
import type { Standings } from '@/lib/standings/server'
import { LeagueLogo } from '@/components/brand/LeagueLogo'
import { rowItemName } from '@/components/brand/RowItemMark'
import { TeamLogo } from '@/components/brand/TeamMark'
import { AppHeader } from '@/components/layout/AppHeader'
import { ScreenError } from '@/components/layout/RouteStates'
import { RowsSkeleton } from '@/components/layout/Skeleton'
import { Segmented } from '@/components/signal/Segmented'
import { CHIP, CHIP_ON } from '@/components/timeline/signalClasses'
import { isCollege } from '@/lib/model/types'
import { standingsQuery } from '@/lib/standings/queries'
import { cn } from '@/lib/utils'
import { useViewer } from '@/lib/viewer/useViewer'

type Standing = Standings['teams'][number]
type View = Standings['views'][number]
type Table = View['tables'][number]

export function StandingsScreen({
  league,
  teamId,
}: {
  league: League
  /** The Team they were opened from. */
  teamId?: string
}) {
  const standings = useQuery(standingsQuery(league))
  return (
    <div className="mx-auto max-w-xl px-4 pb-16">
      <AppHeader />
      <h1 className="mt-2 mb-4 flex items-center gap-2 text-xl font-bold tracking-tight">
        <span aria-hidden="true" className="flex">
          <LeagueLogo league={league} size={24} />
        </span>
        {rowItemName(league)} standings
      </h1>
      {standings.isPending ? (
        <RowsSkeleton rows={12} label="Loading standings" />
      ) : standings.data === undefined ? (
        <ScreenError
          error={standings.error}
          onRetry={() => standings.refetch()}
        />
      ) : (
        <Views standings={standings.data} teamId={teamId} />
      )}
    </div>
  )
}

function Views({
  standings: s,
  teamId,
}: {
  standings: Standings
  teamId?: string
}) {
  const { data } = useViewer()
  const [viewId, setViewId] = useState<View['id']>('conference')
  const [picked, setPicked] = useState<string | null>(null)
  const view = s.views.find((v) => v.id === viewId) ?? s.views.at(0)
  if (!view) return <p className="text-sm text-muted">No standings yet.</p>

  const teams = new Map(s.teams.map((t) => [t.key, t]))
  const followed = new Set(
    (data?.follows ?? []).flatMap((f) =>
      f.follow.kind === 'team' ? [f.follow.teamId] : [],
    ),
  )
  const from = teamId ? s.teams.find((t) => t.teamId === teamId) : undefined
  // Too many college conferences to read down: one at a time, the Team's
  // own or a followed one's at first.
  const single = isCollege(s.league) && view.id === 'conference'
  const first =
    from ?? s.teams.find((t) => t.teamId !== null && followed.has(t.teamId))
  const names = view.tables.map((t) => t.name)
  const conference =
    [picked, first?.conference?.name].find((n) => n && names.includes(n)) ??
    names[0]
  // The one it opened on first, so it's in sight at the start of the row.
  const opened = first?.conference?.name
  const row = [...names].sort(
    (a, b) => Number(b === opened) - Number(a === opened),
  )
  const tables = single
    ? view.tables.filter((t) => t.name === conference)
    : from
      ? fromFirst(view, from, teams)
      : view.tables
  return (
    <div className="flex flex-col gap-5">
      {s.views.length > 1 && (
        <Segmented
          label="Standings"
          fill
          value={view.id}
          options={s.views.map((v) => [v.id, v.label] as const)}
          onChange={setViewId}
        />
      )}
      {single && (
        <ul
          aria-label="Conferences"
          className="rail -mx-4 flex gap-1.5 px-4 py-0.5 [scrollbar-width:none] md:mx-0 md:flex-wrap md:px-0"
        >
          {row.map((n) => (
            <li key={n} className="shrink-0">
              <button
                type="button"
                aria-pressed={n === conference}
                onClick={() => setPicked(n)}
                className={cn(
                  'flex h-8 items-center rounded-control px-2.5 text-3xs font-bold uppercase',
                  CHIP,
                  n === conference && CHIP_ON,
                )}
              >
                {n}
              </button>
            </li>
          ))}
        </ul>
      )}
      {tables.map((t) => (
        <StandingsTable
          key={t.name}
          league={s.league}
          view={view}
          table={t}
          teams={teams}
          followed={followed}
          teamId={teamId}
        />
      ))}
      {s.season && (
        <p className="font-label text-3xs text-muted">
          {s.season.replace('-', '–')}
        </p>
      )}
    </div>
  )
}

/** The Team's own division, then the rest of its conference, then the others. */
function fromFirst(
  view: View,
  from: Standing,
  teams: ReadonlyMap<string, Standing>,
): Array<Table> {
  const rank = (t: Table) =>
    view.id === 'division' && t.rows.some((r) => r.key === from.key)
      ? 0
      : teams.get(t.rows[0]?.key)?.conference?.name === from.conference?.name
        ? 1
        : 2
  return [...view.tables].sort((a, b) => rank(a) - rank(b))
}

type Column = 'PTS' | 'CONF' | 'W-L' | 'GB' | 'STRK'

const WIDTHS: Record<Column, string> = {
  PTS: 'w-9',
  CONF: 'w-11',
  'W-L': 'w-14',
  GB: 'w-10',
  STRK: 'w-12',
}

/** What a League counts: games back, the NHL's points, college's conference. */
function columnsOf(league: League, view: View): Array<Column> {
  if (league === 'nhl') return ['PTS', 'W-L', 'STRK']
  if (!isCollege(league)) return ['W-L', 'GB', 'STRK']
  return view.id === 'conference' ? ['CONF', 'W-L', 'STRK'] : ['W-L', 'STRK']
}

function StandingsTable({
  league,
  view,
  table,
  teams,
  followed,
  teamId,
}: {
  league: League
  view: View
  table: Table
  teams: ReadonlyMap<string, Standing>
  followed: ReadonlySet<string>
  teamId?: string
}) {
  const columns = columnsOf(league, view)
  return (
    <div className="overflow-hidden rounded-card border border-border bg-surface py-1">
      <table
        aria-label={table.name}
        className="w-full table-fixed text-[13px] whitespace-nowrap tabular-nums"
      >
        <thead>
          <tr className="border-b border-border text-3xs text-muted uppercase">
            <th
              scope="col"
              className="truncate py-2 pl-3 text-left font-bold text-foreground"
            >
              {table.name}
            </th>
            {columns.map((c) => (
              <th
                key={c}
                scope="col"
                className={cn(
                  'pr-1 text-right font-normal last:pr-3',
                  WIDTHS[c],
                  c === 'W-L' && league === 'nhl' && 'w-[4.5rem]',
                )}
              >
                {c === 'W-L' && league === 'nhl' ? 'W-L-OTL' : c}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {table.rows.map((r) => {
            const t = teams.get(r.key)
            if (!t) return null
            const here = teamId !== undefined && t.teamId === teamId
            const mine = here || (t.teamId !== null && followed.has(t.teamId))
            const cut = table.cuts.find(
              (c) => table.rows[c.after - 1]?.key === r.key,
            )
            const value: Record<Column, string> = {
              PTS: String(t.points ?? '–'),
              CONF: t.conferenceRecord ?? '–',
              'W-L': t.record,
              GB: r.gamesBack ?? '–',
              STRK: t.streak ?? '–',
            }
            return (
              <Fragment key={r.key}>
                <tr
                  aria-current={here || undefined}
                  className={cn(
                    !cut && 'border-b border-border last:border-b-0',
                    here && 'bg-notice',
                    t.clinched === 'out' && 'text-muted',
                  )}
                >
                  <th scope="row" className="p-0 text-left font-medium">
                    <TeamCell team={t} rank={r.rank} bold={mine} />
                  </th>
                  {columns.map((c) => (
                    <td
                      key={c}
                      className={cn(
                        'pr-1 text-right last:pr-3',
                        mine && c !== 'GB' && c !== 'STRK' && 'font-bold',
                        (c === 'GB' ||
                          (c === 'STRK' && !t.streak?.startsWith('W'))) &&
                          'text-muted',
                      )}
                    >
                      {value[c]}
                    </td>
                  ))}
                </tr>
                {cut && (
                  <tr data-playoff-cut="">
                    <td colSpan={columns.length + 1} className="px-3 py-1">
                      <span className="flex items-center gap-2 text-3xs text-muted uppercase before:h-0.5 before:flex-1 before:bg-muted after:h-0.5 after:flex-1 after:bg-muted">
                        {cut.label}
                      </span>
                    </td>
                  </tr>
                )}
              </Fragment>
            )
          })}
        </tbody>
      </table>
    </div>
  )
}

function TeamCell({
  team: t,
  rank,
  bold,
}: {
  team: Standing
  rank: number
  bold: boolean
}) {
  const inside = (
    <>
      <span className="w-5 shrink-0 text-right font-normal text-muted">
        {rank}
      </span>
      <span
        aria-hidden="true"
        className="flex size-[22px] shrink-0 items-center justify-center"
      >
        <TeamLogo team={t} size={22} />
      </span>
      <span
        title={t.name}
        className={cn('truncate text-sm', bold && 'font-bold')}
      >
        {t.shortName}
      </span>
      {t.clinched && (
        <>
          {t.clinched === 'in' && (
            <span aria-hidden="true" className="text-2xs text-muted">
              ✓
            </span>
          )}
          <span className="sr-only">
            {t.clinched === 'in' ? 'clinched' : 'eliminated'}
          </span>
        </>
      )}
    </>
  )
  const className = 'flex h-11 min-w-0 items-center gap-2 pl-1.5'
  return t.teamId ? (
    <Link
      to="/teams/$teamId"
      params={{ teamId: t.teamId }}
      className={cn(className, 'hover:underline')}
    >
      {inside}
    </Link>
  ) : (
    <span className={className}>{inside}</span>
  )
}
