/**
 * Last night's recap (CONTEXT.md), from its card or the menu, whether or
 * not the card was put away: what was settled, each Matchup, and the plays
 * that decided it.
 */

import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { useState } from 'react'
import { Score, nightFigure, nightScore } from './LastNightParts'
import type { NightMatchup } from './LastNightParts'
import type { LastNight } from '@/lib/lastNight/server'
import { AppHeader } from '@/components/layout/AppHeader'
import { ScreenError } from '@/components/layout/RouteStates'
import { RowsSkeleton } from '@/components/layout/Skeleton'
import { PlaySheet } from '@/components/games/PlayDetailScreen'
import { profitText, toneOf } from '@/components/predictions/PredictionParts'
import { PredictionSheet } from '@/components/predictions/PredictionSheet'
import { SectionLabel } from '@/components/signal/Section'
import { lastNightQuery } from '@/lib/lastNight/server'
import { predictionsQuery } from '@/lib/kalshi/queries'
import { useToday } from '@/lib/timeline/useToday'
import { useViewer } from '@/lib/viewer/useViewer'
import { cn } from '@/lib/utils'

const money = (n: number) =>
  profitText({ dollars: n, percent: null }, 'dollars')

export function LastNightScreen() {
  const { data: viewerState, isPending } = useViewer()
  const signedIn = Boolean(viewerState?.viewer)
  const today = useToday()
  const query = useQuery({ ...lastNightQuery(today), enabled: signedIn })
  return (
    <div className="mx-auto max-w-xl px-4 pb-16">
      <AppHeader />
      <h1 className="mb-4 text-xl font-bold tracking-tight">Last night</h1>
      {isPending ? null : !signedIn ? (
        <p className="mt-16 text-center text-sm text-muted">
          Sign in to see last night.
        </p>
      ) : query.data ? (
        <Recap night={query.data} />
      ) : query.isPending ? (
        <RowsSkeleton label="Loading Last night" />
      ) : (
        <ScreenError error={query.error} onRetry={() => query.refetch()} />
      )}
    </div>
  )
}

export function Recap({ night }: { night: LastNight }) {
  const [playId, setPlayId] = useState<string | null>(null)
  const matchups = night.matchups ?? []
  const moved = matchups.filter((m) => m.moved !== false)
  const still = matchups.filter((m) => m.moved === false)
  return (
    <div className="flex flex-col gap-3">
      {night.predictions && <Settled predictions={night.predictions} />}
      {matchups.length > 0 && (
        <section>
          <SectionLabel title="Matchups" />
          <div className="flex flex-col gap-3">
            {moved.map((m) => (
              <Matchup key={m.leagueId} m={m} />
            ))}
            {still.length > 0 && (
              <ul className="divide-y divide-border rounded-card bg-surface">
                {still.map((m) => (
                  <li key={m.leagueId}>
                    <Link
                      to="/fantasy/$leagueId"
                      params={{ leagueId: m.leagueId }}
                      className="flex min-h-14 items-center gap-3 px-4 py-2.5"
                    >
                      <span className="min-w-0 flex-1">
                        <span className="block truncate font-semibold">
                          {m.league}
                        </span>
                        <span className="block text-xs text-muted">
                          No change
                        </span>
                      </span>
                      <Score {...nightScore(m)} className="font-bold" />
                    </Link>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </section>
      )}
      {night.moments.length > 0 && (
        <section>
          <SectionLabel title="What decided it" />
          <ul className="divide-y divide-border rounded-card bg-surface">
            {night.moments.map((m) => (
              <li key={m.id}>
                <button
                  type="button"
                  aria-haspopup="dialog"
                  onClick={() => setPlayId(m.id)}
                  className="block w-full px-4 py-3 text-left"
                >
                  <span className="flex items-center gap-1.5 font-label text-3xs text-muted uppercase">
                    <span
                      aria-hidden="true"
                      className="size-2.5 rounded-[3px] bg-muted"
                      style={{ background: m.color ?? undefined }}
                    />
                    <span className="font-bold text-foreground">{m.team}</span>
                    <span>· {m.when}</span>
                  </span>
                  <span className="mt-0.5 block text-[15px] leading-snug font-semibold">
                    {m.headline}
                  </span>
                  <span className="block text-xs font-medium">{m.line}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
      {playId && <PlaySheet playId={playId} onClose={() => setPlayId(null)} />}
    </div>
  )
}

function Settled({
  predictions: { total, won, lost, staked, rows },
}: {
  predictions: NonNullable<LastNight['predictions']>
}) {
  const { data } = useQuery({ ...predictionsQuery(), refetchInterval: false })
  const [openId, setOpenId] = useState<string | null>(null)
  const open = data?.find((p) => p.id === openId)
  if (rows.length === 0)
    return (
      <section className="rounded-card bg-surface px-4 py-3.5">
        <h2 className="font-label text-3xs text-muted uppercase">
          Predictions
        </h2>
        <p className="mt-1 text-[15px] font-semibold">None settled</p>
      </section>
    )
  return (
    <>
      <section className="rounded-card bg-surface px-4 py-3.5">
        <h2 className="font-label text-3xs text-muted uppercase">
          Predictions
        </h2>
        {total !== null && (
          <p
            className={cn(
              'text-[56px] leading-[1.15] font-bold tracking-tight tabular-nums',
              toneOf(total),
            )}
          >
            {money(total)}
          </p>
        )}
        <p className="mt-1 font-label text-3xs text-muted uppercase">
          {[
            won > 0 && `${won} won`,
            lost > 0 && `${lost} lost`,
            `Staked $${staked.toFixed(2)}`,
          ]
            .filter(Boolean)
            .join(' · ')}
        </p>
      </section>
      <ul className="divide-y divide-border rounded-card bg-surface">
        {rows.map((r) => (
          <li key={r.id}>
            <button
              type="button"
              aria-haspopup="dialog"
              onClick={() => setOpenId(r.id)}
              className="flex min-h-14 w-full items-center gap-3 px-4 py-2.5 text-left"
            >
              <span
                aria-hidden="true"
                className={cn(
                  'size-2.5 shrink-0 rounded-full border border-muted',
                  r.outcome === 'Won' && 'border-foreground bg-foreground',
                )}
              />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-[15px] font-semibold">
                  {r.title}
                </span>
                <span className="block truncate text-xs text-muted tabular-nums">
                  {r.note}
                </span>
              </span>
              <span className="shrink-0 text-right">
                <span className="block font-label text-3xs text-muted uppercase">
                  {r.outcome}
                </span>
                <span
                  className={cn(
                    'block text-[15px] font-bold tabular-nums',
                    toneOf(r.pnl),
                  )}
                >
                  {money(r.pnl)}
                </span>
              </span>
            </button>
          </li>
        ))}
      </ul>
      {open && (
        <PredictionSheet prediction={open} onClose={() => setOpenId(null)} />
      )}
    </>
  )
}

function Matchup({ m }: { m: NightMatchup }) {
  const s = nightScore(m)
  const side = (which: 'mine' | 'opponent', behind: boolean) => (
    <span className={cn('min-w-0', which === 'opponent' && 'text-right')}>
      <span
        className={cn(
          'block text-3xl leading-tight font-bold tracking-tight tabular-nums',
          behind && 'text-muted',
        )}
      >
        {s[which]}
      </span>
      <span className={cn('block truncate text-sm', behind && 'text-muted')}>
        {m[which].name}
      </span>
    </span>
  )
  return (
    <Link
      to="/fantasy/$leagueId"
      params={{ leagueId: m.leagueId }}
      className="block overflow-hidden rounded-card bg-surface"
    >
      <span className="block px-4 py-3.5">
        <span className="mb-1 flex justify-between gap-3 font-label text-3xs text-muted uppercase">
          <span className="truncate">{m.league}</span>
          {m.was && (
            <span className="shrink-0">
              Was {nightFigure(m, m.was.mine)} –{' '}
              {nightFigure(m, m.was.opponent)}
            </span>
          )}
        </span>
        <span className="grid grid-cols-2 gap-3">
          {side('mine', s.ahead < 0)}
          {side('opponent', s.ahead > 0)}
        </span>
      </span>
      {m.categories && m.categories.length > 0 && (
        <span className="well rail flex [scrollbar-width:none] px-2 py-2.5">
          {m.categories.map((c) => (
            <span
              key={c.label}
              className="min-w-9 flex-1 text-center text-xs tabular-nums"
            >
              <span
                className={cn(
                  'block font-label text-[10px]',
                  c.leader === 'mine' ? 'font-bold' : 'text-muted',
                )}
              >
                {c.label}
              </span>
              <span
                className={cn(
                  'block',
                  c.leader === 'mine' ? 'font-bold' : 'text-muted',
                )}
              >
                {c.mine}
              </span>
              <span
                className={cn(
                  'block',
                  c.leader === 'opponent' ? 'font-bold' : 'text-muted',
                )}
              >
                {c.opponent}
              </span>
            </span>
          ))}
        </span>
      )}
    </Link>
  )
}
