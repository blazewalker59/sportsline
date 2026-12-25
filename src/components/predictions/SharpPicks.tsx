/**
 * Sharp picks (CONTEXT.md, "Sharp pick"; docs/adr/0006): the day's five
 * Kalshi prices furthest below the sharp books' fair price, after
 * Kalshi's fee, and one combo; each graded by how much edge it really has,
 * re-checked until its Game starts, then judged by the closing price and
 * the result. Plus the picks' own track record.
 */

import { useMemo, useState } from 'react'
import { Link } from '@tanstack/react-router'
import type { SharpPick } from '@/lib/sharp/server'
import type { RecordEntry } from '@/lib/kalshi/record'
import { LeagueLogo } from '@/components/brand/LeagueLogo'
import { CalibrationChart } from '@/components/charts/lazy'
import { calibrationOf } from '@/lib/kalshi/record'
import { picksRecord } from '@/lib/sharp/record'
import { useSharpHistory, useSharpSlate } from '@/lib/sharp/useSharp'
import { bannerVisible, kalshiEventUrl, slateSummary } from '@/lib/sharp/view'
import { sportsDayOf } from '@/lib/model/sportsDay'
import { formatPrice } from '@/lib/model/price'
import { usePriceDisplay } from '@/lib/viewer/useViewer'
import { useStoredValue } from '@/lib/useStoredValue'
import { StatGrid, StatTile } from '@/components/layout/StatTile'
import { InlineError } from '@/components/layout/RouteStates'
import { SectionLabel } from '@/components/signal/Section'
import { cn } from '@/lib/utils'
import { clockTime, shortDay } from '@/lib/time/format'
import { useTimeZone } from '@/lib/time/useTimeZone'
import { pluralize } from '@/lib/plural'

const cents = (p: number) => `${Math.round(p * 100)}¢`
const pct1 = (p: number) => `${(p * 100).toFixed(1)}%`
const pts = (p: number) =>
  `${p >= 0 ? '+' : '−'}${Math.abs(p * 100).toFixed(1)} pts`

const SOURCE_NAMES: Record<string, string> = {
  pinnacle: 'Pinnacle',
  novig: 'Novig',
  polymarket: 'Polymarket',
  betonline: 'BetOnline',
  draftkings: 'DraftKings',
}

const KIND_NAMES = { moneyline: 'Winner', spread: 'Spread', total: 'Total' }

/** Grades as key caps: Strong is the inked one, Thin reads faint. */
const GRADES = {
  strong: { label: 'Strong', className: 'key-ink' },
  edge: { label: 'Edge', className: '' },
  thin: { label: 'Thin', className: 'text-muted' },
} as const

/** A key cap that is a label, not a control (a grade). */
const CAP =
  'key inline-flex shrink-0 items-center rounded-[7px] px-1.5 font-bold uppercase tabular-nums'

/** A key (Signal): a raised cap, its label in the manual's face. */
const KEY =
  'key inline-flex items-center justify-center rounded-control px-3 text-3xs font-bold uppercase'

const DISMISSED_KEY = 'sportsline:sharp-banner-dismissed'

/**
 * On the Timeline's Predictions Scope: "Sharp picks available" for today's
 * slate, dismissable for the day; open, the picks in line.
 */
export function SharpPicksBanner() {
  const slate = useSharpSlate()
  const [dismissed, setDismissed] = useStoredValue(DISMISSED_KEY)
  const [open, setOpen] = useState(false)
  const data = slate.data
  const today = sportsDayOf(new Date())
  if (!data || data.day !== today || !bannerVisible(data.day, dismissed))
    return null
  const summary = slateSummary(data.picks)
  const dismiss = () => setDismissed(data.day)
  return (
    <section className="overflow-hidden rounded-card bg-surface">
      <div className="flex items-center">
        <button
          type="button"
          onClick={() => setOpen((o) => !o)}
          aria-expanded={open}
          className="flex min-w-0 flex-1 items-center gap-2 px-3 py-2 text-left"
        >
          <span className="led led-ink" aria-hidden="true" />
          <span className="min-w-0 flex-1">
            <span className="block text-[13px] font-bold">
              Sharp picks available
            </span>
            <span className="block truncate text-2xs text-muted">
              {pluralize(summary.singles, 'pick')}
              {summary.hasCombo && ' + combo'}
              {summary.strong > 0 && ` · ${summary.strong} strong`}
              {summary.best &&
                ` · best ${summary.best.title} ${pts(summary.best.edge)}`}
            </span>
          </span>
          <span
            className={cn(
              'text-muted transition-transform',
              open && 'rotate-180',
            )}
            aria-hidden
          >
            ▾
          </span>
        </button>
        <button
          type="button"
          onClick={dismiss}
          aria-label="Dismiss sharp picks for today"
          className="self-stretch px-3 text-muted hover:text-foreground"
        >
          ✕
        </button>
      </div>
      {open && (
        <div className="border-t border-border">
          <SharpPicksList picks={data.picks} flush />
          <Link
            to="/predictions"
            className="block border-t border-border px-3 py-2.5 text-center text-3xs font-bold uppercase underline underline-offset-2"
          >
            Picks record ›
          </Link>
        </div>
      )}
    </section>
  )
}

/** The slate: one compact row per pick, then the combo; tap a row for more. */
function SharpPicksList({
  picks,
  flush = false,
}: {
  picks: ReadonlyArray<SharpPick>
  /** Inside another card: no border of its own. */
  flush?: boolean
}) {
  const singles = picks.filter((p) => p.kind === 'single')
  const combo = picks.find((p) => p.kind === 'combo')
  return (
    <ol
      className={cn(
        'divide-y divide-border',
        !flush && 'overflow-hidden rounded-card bg-surface',
      )}
    >
      {singles.map((p) => (
        <li key={p.id}>
          <PickRow pick={p} />
        </li>
      ))}
      {combo && (
        <li>
          <ComboRow pick={combo} />
        </li>
      )}
    </ol>
  )
}

export function SharpPicksSection() {
  const slate = useSharpSlate()
  if (slate.isPending) return null
  const data = slate.data
  return (
    <section className="flex flex-col gap-2">
      <SectionLabel title="Sharp picks" index="E2" className="mb-0">
        {data && <span className="uppercase">{shortDay(data.day)}</span>}
      </SectionLabel>
      {!data && slate.isError ? (
        <InlineError
          what="today’s Sharp picks"
          error={slate.error}
          onRetry={() => slate.refetch()}
        />
      ) : !data ? (
        <p className="well rounded-card px-4 py-5 text-center text-sm text-muted">
          No Sharp picks yet.
        </p>
      ) : (
        <SharpPicksList picks={data.picks} />
      )}
      <PicksRecord />
    </section>
  )
}

/** Where the pick stands: its start time, then live, then the result. */
function statusOf(
  p: SharpPick,
  timeZone: string | null,
): { text: string; tone: 'good' | 'bad' | null } {
  if (p.result === 'won') return { text: 'Won', tone: 'good' }
  if (p.result === 'lost') return { text: 'Lost', tone: 'bad' }
  if (Date.now() >= Date.parse(p.startsAt)) return { text: 'Live', tone: null }
  return { text: clockTime(p.startsAt, timeZone), tone: null }
}

function StatusText({ pick }: { pick: SharpPick }) {
  const s = statusOf(pick, useTimeZone())
  return (
    <span
      className={cn(
        'flex shrink-0 items-center gap-1.5 text-3xs uppercase',
        s.tone === 'good'
          ? 'font-bold text-positive'
          : s.tone === 'bad'
            ? 'font-bold text-negative'
            : 'text-muted',
      )}
    >
      {s.text === 'Live' && (
        <span className="led led-pulse" aria-hidden="true" />
      )}
      {s.tone === 'good' ? '● ' : s.tone === 'bad' ? '○ ' : ''}
      {s.text}
    </span>
  )
}

/** The grade and the edge in one chip: "Strong +3.1". */
function EdgeChip({ pick: p }: { pick: SharpPick }) {
  return (
    <span
      data-grade={p.grade}
      className={cn(CAP, 'h-7 gap-1 text-3xs', GRADES[p.grade].className)}
    >
      {(p.edge >= 0 ? '+' : '−') + Math.abs(p.edge * 100).toFixed(1)}{' '}
      {GRADES[p.grade].label}
    </span>
  )
}

function KalshiLink({
  ticker,
  gameTitle,
}: {
  ticker: string
  gameTitle?: string | null
}) {
  return (
    <a
      href={kalshiEventUrl(ticker, gameTitle)}
      target="_blank"
      rel="noreferrer"
      onClick={(e) => e.stopPropagation()}
      className={cn(KEY, 'h-8')}
    >
      Open in Kalshi
    </a>
  )
}

function PickRow({ pick: p }: { pick: SharpPick }) {
  const [open, setOpen] = useState(false)
  const display = usePriceDisplay()
  const timeZone = useTimeZone()
  return (
    <div>
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        className="flex w-full flex-col gap-1 px-4 py-3 text-left"
      >
        <span className="flex items-center gap-2">
          {p.league && <LeagueLogo league={p.league} size={14} />}
          <span className="truncate text-sm font-bold">{p.title}</span>
          <span className="truncate text-3xs text-muted uppercase">
            {p.gameLabel}
          </span>
          <span className="ml-auto">
            <EdgeChip pick={p} />
          </span>
        </span>
        <span className="flex items-baseline gap-2 text-[12px] tabular-nums">
          <span className="min-w-0 flex-1 truncate text-muted">
            Kalshi{' '}
            <b className="text-foreground">{formatPrice(p.price, display)}</b> ·
            sharp books <b className="text-foreground">{pct1(p.fair)}</b>
          </span>
          <StatusText pick={p} />
        </span>
      </button>
      {open && (
        <div className="flex flex-col gap-2 px-4 pb-3 text-[12px] text-muted tabular-nums">
          <p>
            {cents(p.price)} + {cents(p.fee)} fee
            {p.marketKind && ` · ${KIND_NAMES[p.marketKind]}`}
            {p.side && ` · ${p.side.toUpperCase()}`} ·{' '}
            {clockTime(p.startsAt, timeZone)}
          </p>
          {p.form && (
            <p>
              <b className="text-foreground">
                {p.form.lean > 0.05 ? '▲ ' : p.form.lean < -0.05 ? '▼ ' : '· '}
                {p.form.lean > 0.05
                  ? 'Form backs it'
                  : p.form.lean < -0.05
                    ? 'Form leans against'
                    : 'Form is even'}
              </b>
              : {p.form.note}
            </p>
          )}
          <div className="flex flex-wrap items-center gap-1.5 text-2xs">
            {p.sources.map((s) => (
              <span key={s.source} className="well rounded-[6px] px-1.5 py-0.5">
                {SOURCE_NAMES[s.source] ?? s.source}{' '}
                {pct1(p.side === 'no' ? 1 - s.prob : s.prob)}
              </span>
            ))}
            {p.marketTicker && (
              <span className="ml-auto">
                <KalshiLink ticker={p.marketTicker} gameTitle={p.gameTitle} />
              </span>
            )}
          </div>
        </div>
      )}
    </div>
  )
}

function ComboRow({ pick: p }: { pick: SharpPick }) {
  const [open, setOpen] = useState(false)
  const display = usePriceDisplay()
  const worth = formatPrice(p.worthItUnder ?? 0, display)
  const legs = p.legs ?? []
  return (
    <div>
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        className="flex w-full flex-col gap-1 px-4 py-3 text-left"
      >
        <span className="flex items-center gap-2">
          <span className="text-sm font-bold">Combo</span>
          <span className="min-w-0 flex-1 truncate text-3xs text-muted uppercase">
            {legs.map((l) => l.title).join(' + ')}
          </span>
          <EdgeChip pick={p} />
        </span>
        <span className="flex items-baseline gap-2 text-[12px] tabular-nums">
          <span className="min-w-0 flex-1 truncate text-muted">
            {display === 'multiplier' ? 'Take it at' : 'Take it under'}{' '}
            <b className="text-foreground">{worth}</b>
            {display === 'multiplier' ? ' or more' : ''} · sharp books{' '}
            <b className="text-foreground">{pct1(p.fair)}</b>
          </span>
          {p.result && <StatusText pick={p} />}
        </span>
      </button>
      {open && (
        <div className="px-4 pb-3 text-[12px] text-muted tabular-nums">
          <ul className="flex flex-col gap-1">
            {legs.map((l) => (
              <li
                key={l.marketTicker + l.side}
                className="flex items-center gap-2"
              >
                <LeagueLogo league={l.league} size={12} />
                <span className="min-w-0 flex-1 truncate">
                  <b className="text-foreground">{l.title}</b> {l.gameLabel}
                </span>
                <span>
                  {l.result === 'won' ? '● ' : l.result === 'lost' ? '○ ' : ''}
                  {formatPrice(l.price, display)} · {pct1(l.fair)}
                </span>
                <a
                  href={kalshiEventUrl(l.marketTicker, l.gameTitle)}
                  target="_blank"
                  rel="noreferrer"
                  aria-label={`Open ${l.gameLabel} in Kalshi`}
                  className="shrink-0 font-bold text-foreground underline underline-offset-2"
                >
                  Kalshi
                </a>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  )
}

/** The picks' track record: closing line value, results, return, calibration. */
function PicksRecord() {
  const history = useSharpHistory()
  const rows = useMemo(() => history.data ?? [], [history.data])
  const record = useMemo(() => picksRecord(rows), [rows])
  const calibration = useMemo(
    () =>
      calibrationOf(
        rows
          .filter((r) => r.kind === 'single')
          .map((r): RecordEntry => ({
            id: r.id,
            kind: 'single',
            title: '',
            cost: r.price,
            status: r.result ? 'settled' : 'open',
            result: r.result,
            pnl: null,
            madeAt: `${r.day}T12:00:00Z`,
            settledAt: null,
            legs: [],
            entryChance: r.fair,
          })),
        { from: null, to: null },
      ),
    [rows],
  )
  if (rows.length === 0) return null
  const s = record.singles
  const tiles = [
    {
      label: 'Beat the close',
      value: s.closed ? `${Math.round((s.beatClose / s.closed) * 100)}%` : '—',
      sub: s.closed ? `${s.beatClose} of ${s.closed}` : undefined,
    },
    {
      label: 'Avg vs close',
      value: s.avgClv === null ? '—' : pts(s.avgClv),
    },
    {
      label: 'Record',
      value: `${s.won}–${s.lost}`,
      sub:
        s.roi === null
          ? 'none settled'
          : `${s.roi >= 0 ? '+' : '−'}${Math.abs(Math.round(s.roi * 100))}% return`,
    },
  ]
  return (
    <div className="flex flex-col gap-2">
      <SectionLabel title="Picks record" as="h3" className="mb-0">
        {pluralize(s.picks, 'pick')}
      </SectionLabel>
      <StatGrid>
        {tiles.map((t) => (
          <StatTile key={t.label} label={t.label} value={t.value} sub={t.sub} />
        ))}
      </StatGrid>
      <div className="rounded-card bg-surface px-4 py-3">
        <div className="grid grid-cols-[minmax(0,1fr)_2.5rem_3.5rem_3.5rem_3.5rem] gap-x-2 gap-y-2 text-[12px] tabular-nums">
          {['Grade', '#', 'Close', 'W–L', 'Return'].map((h, i) => (
            <span
              key={h}
              className={cn(
                'text-3xs text-muted uppercase',
                i > 0 && 'text-right',
              )}
            >
              {h}
            </span>
          ))}
          {[...record.byGrade, record.combos].map((l) => (
            <Fragmentless key={l.label} line={l} />
          ))}
        </div>
      </div>
      {calibration.count >= 10 && (
        <CalibrationChart
          calibration={calibration}
          copy={{
            x: 'Fair chance at the pick',
            y: 'How often it won',
            legend: 'Picks, by fair chance',
            versus: 'the fair price said',
            against: 'vs fair price',
            at: 'Fair at',
            noun: 'settled picks',
          }}
        />
      )}
    </div>
  )
}

function Fragmentless({
  line: l,
}: {
  line: ReturnType<typeof picksRecord>['all']
}) {
  return (
    <>
      <span>{l.label}</span>
      <span className="text-right text-muted">{l.picks}</span>
      <span className="text-right">
        {l.avgClv === null ? '—' : pts(l.avgClv)}
      </span>
      <span className="text-right">
        {l.won}–{l.lost}
      </span>
      <span className="text-right">
        {l.roi === null
          ? '—'
          : `${l.roi >= 0 ? '+' : '−'}${Math.abs(Math.round(l.roi * 100))}%`}
      </span>
    </>
  )
}
