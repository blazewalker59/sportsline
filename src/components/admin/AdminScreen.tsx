/**
 * The admin screen (docs/adr/0018), for the owner: who has an account and
 * how each uses Sportsline, then its health (docs/adr/0005): the background
 * jobs' heartbeats and errors grouped by kind. Usage only, and view only but
 * for the sign-up list (docs/adr/0023).
 */

import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { SignUpList } from './SignUpList'
import type {
  AccountUsage,
  ErrorView,
  JobView,
  OpsHealth,
  UsageTotals,
} from '@/lib/ops/server'
import { AppHeader } from '@/components/layout/AppHeader'
import { InlineError, ScreenError } from '@/components/layout/RouteStates'
import {
  RowsSkeleton,
  Skeleton,
  SkeletonStatus,
} from '@/components/layout/Skeleton'
import { timeAgo, useNow } from '@/components/timeline/format'
import {
  accountsQuery,
  opsHealthQuery,
  usageTotalsQuery,
} from '@/lib/ops/queries'
import { Num } from '@/components/signal/Num'
import { SectionLabel } from '@/components/signal/Section'
import { cn } from '@/lib/utils'
import {
  dateTime,
  formatDay,
  formatNumber,
  shiftDay,
  shortDate,
  shortDay,
} from '@/lib/time/format'
import { useTimeZone } from '@/lib/time/useTimeZone'

const DAY_MS = 24 * 3_600_000

export function AdminScreen() {
  const totals = useQuery(usageTotalsQuery())
  const health = useQuery(opsHealthQuery())
  return (
    <div className="mx-auto max-w-xl px-4 pb-16 lg:max-w-5xl">
      <AppHeader />
      <h1 className="mb-4 text-xl font-bold tracking-tight">Admin</h1>
      <div className="flex flex-col gap-6">
        {totals.isPending ? (
          <TilesSkeleton />
        ) : totals.data === undefined ? (
          <ScreenError error={totals.error} onRetry={() => totals.refetch()} />
        ) : (
          <Totals totals={totals.data} />
        )}
        <Accounts />
        <SignUpList />
        {health.isPending ? (
          <TilesSkeleton />
        ) : health.data === undefined ? (
          <InlineError
            error={health.error}
            onRetry={() => health.refetch()}
            what="health"
          />
        ) : (
          <Health health={health.data} />
        )}
      </div>
    </div>
  )
}

function TilesSkeleton() {
  return (
    <SkeletonStatus>
      <Skeleton className="h-32 w-full rounded-card" />
    </SkeletonStatus>
  )
}

function Totals({ totals }: { totals: UsageTotals }) {
  const most = Math.max(1, ...totals.weeks.map((w) => w.count))
  const signUps = totals.weeks.reduce((n, w) => n + w.count, 0)
  return (
    <div className="grid gap-5 rounded-card bg-surface p-4 lg:grid-cols-2 lg:gap-8">
      <div className="grid grid-cols-4 gap-2 self-center">
        <Figure label="Accounts" value={totals.accounts} />
        <Figure label="New 30d" value={totals.joined} />
        <Figure label="Seen 7d" value={totals.active7} />
        <Figure label="Seen 30d" value={totals.active30} />
      </div>
      <div>
        <div
          role="img"
          aria-label={`${signUps} sign-ups in ${totals.weeks.length} weeks`}
          className="grid h-14 grid-flow-col items-end gap-1"
        >
          {totals.weeks.map((w) => (
            <span
              key={w.from}
              title={`${shortDay(w.from)} · ${w.count}`}
              className={cn(
                'min-h-1 rounded-[3px]',
                w.count > 0 ? 'bg-foreground' : 'bg-notice',
              )}
              style={{ height: `${(w.count / most) * 100}%` }}
            />
          ))}
        </div>
        <div className="mt-1.5 flex justify-between text-3xs text-muted uppercase">
          <span>{shortDay(totals.weeks[0].from)}</span>
          <span>Sign-ups a week</span>
          <span>Now</span>
        </div>
      </div>
    </div>
  )
}

/** "Today", "Yesterday", "Dec 4", or "Dec 2025" once it's not this year. */
function dayLabel(day: string | null, today: string): string {
  if (day === null) return '–'
  if (day >= today) return 'Today'
  if (day === shiftDay(today, -1)) return 'Yesterday'
  return day.slice(0, 4) === today.slice(0, 4)
    ? shortDay(day)
    : formatDay(day, { month: 'short', year: 'numeric' })
}

const COLUMNS =
  'lg:grid lg:grid-cols-[minmax(0,1fr)_repeat(10,4.75rem)] lg:items-center lg:gap-x-1'

const HEADS = [
  'Joined',
  'Seen',
  'Web',
  'Mac',
  'iPhone',
  'Agents',
  'Kalshi',
  'ESPN',
  'Sleeper',
  'Alerts',
]

function Accounts() {
  const query = useInfiniteQuery(accountsQuery())
  if (query.isPending) return <RowsSkeleton rows={3} />
  if (query.data === undefined)
    return (
      <InlineError
        error={query.error}
        onRetry={() => query.refetch()}
        what="accounts"
      />
    )
  const today = query.data.pages[0].today
  return (
    <section>
      <SectionLabel title="Accounts" index="A1" />
      <div className="rounded-card bg-surface">
        <div
          aria-hidden="true"
          className={cn(
            'hidden border-b border-border px-4 py-2 text-3xs text-muted uppercase',
            COLUMNS,
          )}
        >
          <span>Name</span>
          {HEADS.map((head) => (
            <span key={head}>{head}</span>
          ))}
        </div>
        <ul className="divide-y divide-border">
          {query.data.pages
            .flatMap((p) => p.accounts)
            .map((a) => (
              <AccountRow key={a.email} account={a} today={today} />
            ))}
        </ul>
      </div>
      {query.hasNextPage && (
        <button
          type="button"
          onClick={() => void query.fetchNextPage()}
          disabled={query.isFetchingNextPage}
          className="key mt-3 inline-flex h-9 w-full items-center justify-center rounded-control px-3 text-3xs font-bold uppercase"
        >
          More
        </button>
      )}
    </section>
  )
}

function AccountRow({
  account: a,
  today,
}: {
  account: AccountUsage
  today: string
}) {
  const { clients, connections } = a
  const days = [a.joined, a.active, clients.web, clients.mac, clients.iphone]
  const cells: Array<{ text: string; tone?: 'off' | 'bad' }> = [
    ...[...days, clients.agents].map((day) => ({
      text: dayLabel(day, today),
      tone: day === null ? ('off' as const) : undefined,
    })),
    ...[connections.kalshi, connections.espn, connections.sleeper].map((c) =>
      c === 'none'
        ? { text: 'No', tone: 'off' as const }
        : c === 'ok'
          ? { text: 'Yes' }
          : { text: 'Failing', tone: 'bad' as const },
    ),
    a.alerts ? { text: 'On' } : { text: 'Off', tone: 'off' },
  ]
  return (
    <li className={cn('px-4 py-3', COLUMNS)}>
      <div className="min-w-0">
        <span className="block truncate text-sm font-semibold">{a.name}</span>
        <span className="block truncate font-label text-3xs text-muted">
          {a.email}
        </span>
      </div>
      <dl className="mt-3 grid grid-cols-5 gap-x-1 gap-y-2.5 lg:contents">
        {cells.map((cell, i) => (
          <div key={HEADS[i]} className="min-w-0">
            <dt className="text-3xs text-muted uppercase lg:sr-only">
              {HEADS[i]}
            </dt>
            <dd
              className={cn(
                'truncate text-xs font-medium tabular-nums',
                cell.tone === 'off' && 'font-normal text-muted',
                cell.tone === 'bad' && 'text-negative',
              )}
            >
              {cell.text}
            </dd>
          </div>
        ))}
      </dl>
    </li>
  )
}

/** Health lights: Signal's health tones, unlit glow (orange means live). */
const DOT = {
  ok: 'led bg-positive shadow-none',
  failing: 'led bg-warning shadow-none',
  stale: 'led bg-negative shadow-none',
} as const

/** What a per-Viewer job is, in words. */
const JOB_NAMES: Record<string, string> = {
  kalshiPrices: 'Kalshi prices',
  kalshiPositions: 'Kalshi sync',
  espn: 'ESPN sync',
  sleeper: 'Sleeper sync',
  trades: 'Trades',
}

function Health({ health }: { health: OpsHealth }) {
  const now = useNow(15_000)
  const troubled = (jobs: Array<JobView>) =>
    jobs.reduce((n, j) => n + j.troubled, 0)
  const syncs = health.jobs.filter((j) => j.viewers !== null)
  const jobs = health.jobs.filter((j) => j.viewers === null)
  return (
    <>
      <section>
        <SectionLabel title="Health" index="A3" />
        <div className="grid grid-cols-3 gap-x-3 gap-y-4 rounded-card bg-surface p-4 sm:grid-cols-5">
          <Figure label="Jobs down" value={troubled(jobs)} bad />
          <Figure label="Syncs down" value={troubled(syncs)} bad />
          <Figure label="Errors 24h" value={health.errorKinds} bad />
          <Figure label="Alert errors 24h" value={health.alertKinds} bad />
          <Figure label="Live sockets" value={health.sockets} />
        </div>
      </section>
      <div className="grid gap-6 lg:grid-cols-2 lg:items-start">
        <section className="min-w-0">
          <SectionLabel title="Jobs" index="A4" />
          <ul className="divide-y divide-border rounded-card bg-surface">
            {health.jobs.map((j) => (
              <JobRow key={j.name} job={j} now={now} />
            ))}
          </ul>
        </section>
        <section className="min-w-0">
          <SectionLabel title="Errors" index="A5" />
          {health.errors.length === 0 ? (
            <p className="well rounded-card px-4 py-3 text-sm text-muted">
              None
            </p>
          ) : (
            <ul className="divide-y divide-border rounded-card bg-surface">
              {health.errors.map((e, i) => (
                <ErrorRow key={i} error={e} now={now} />
              ))}
            </ul>
          )}
        </section>
      </div>
    </>
  )
}

function JobRow({ job: j, now }: { job: JobView; now: number | null }) {
  return (
    <li className="flex items-start gap-3 px-4 py-2.5">
      <span
        aria-label={j.state}
        role="img"
        className={cn('mt-1.5', DOT[j.state])}
      />
      <span className="min-w-0 flex-1">
        <span className="block text-sm font-medium">
          {JOB_NAMES[j.name] ?? j.name}
          {j.viewers !== null && (
            <span className="ml-1.5 text-xs font-normal text-muted">
              {j.troubled > 0
                ? `${j.troubled} of ${j.viewers} down`
                : j.viewers}
            </span>
          )}
        </span>
        {j.lastError && (
          <span className="block truncate text-xs text-negative">
            {j.lastError}
          </span>
        )}
      </span>
      <span className="text-right text-xs text-muted tabular-nums">
        <span className="block">
          {j.lastOkAt ? `ok ${timeAgo(j.lastOkAt, now)}` : 'never ok'}
        </span>
        <span className="block">
          {j.lastDurationMs !== null &&
            `${(j.lastDurationMs / 1000).toFixed(1)}s · `}
          {formatNumber(j.failures)}/{formatNumber(j.runs)} failed
        </span>
      </span>
    </li>
  )
}

function ErrorRow({ error: e, now }: { error: ErrorView; now: number | null }) {
  const [open, setOpen] = useState(false)
  const timeZone = useTimeZone()
  return (
    <li>
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        className="flex w-full items-start gap-3 px-4 py-2.5 text-left"
      >
        <span className="well mt-0.5 shrink-0 rounded-[5px] px-1.5 py-0.5 text-3xs text-muted uppercase">
          {e.scope}
        </span>
        <span className="min-w-0 flex-1 text-sm leading-snug">{e.message}</span>
        <span className="shrink-0 text-right text-xs text-muted tabular-nums">
          <span className="block font-semibold text-foreground">
            ×{e.count}
          </span>
          <span className="block">
            {now !== null && now - Date.parse(e.lastAt) > DAY_MS
              ? shortDate(e.lastAt, timeZone)
              : timeAgo(e.lastAt, now)}
          </span>
        </span>
      </button>
      {open && (
        <div className="px-4 pb-3 text-xs text-muted">
          <p className="mb-1">
            First seen {dateTime(e.firstAt, timeZone)} · last{' '}
            {dateTime(e.lastAt, timeZone)}
          </p>
          {e.details && (
            <pre className="well max-h-64 overflow-auto rounded-control p-3 text-2xs leading-snug whitespace-pre-wrap">
              {e.details}
            </pre>
          )}
        </div>
      )}
    </li>
  )
}

function Figure({
  label,
  value,
  bad,
}: {
  label: string
  value: number | null
  /** A count that should be none. */
  bad?: boolean
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <Num
        className={cn(
          'text-[28px] sm:text-[34px]',
          bad && value !== null && value > 0 && 'text-negative',
        )}
      >
        {value === null ? '–' : formatNumber(value)}
      </Num>
      <span className="text-3xs text-muted uppercase sm:whitespace-nowrap">
        {label}
      </span>
    </div>
  )
}
