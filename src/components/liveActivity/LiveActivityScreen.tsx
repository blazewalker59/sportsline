/**
 * Live Activity (docs/adr/0014): the one card on the owner's iPhone Lock
 * Screen, through Hark. What it follows (auto, a pinned Game or Matchup,
 * or off), its layout, what's showing now and the last error, and a test.
 * Owner-only: anyone else is told so.
 */

import { useState } from 'react'
import type {
  LiveActivityInput,
  LiveActivityView,
} from '@/lib/liveActivity/schema'
import { AppHeader } from '@/components/layout/AppHeader'
import { InlineError } from '@/components/layout/RouteStates'
import { RowsSkeleton } from '@/components/layout/Skeleton'
import { Segmented } from '@/components/signal/Segmented'
import { SectionLabel } from '@/components/signal/Section'
import { useLiveActivity } from '@/lib/liveActivity/useLiveActivity'
import { clockTime } from '@/lib/time/format'
import { useTimeZone } from '@/lib/time/useTimeZone'
import { useViewer } from '@/lib/viewer/useViewer'
import { cn } from '@/lib/utils'

type Mode = LiveActivityInput['mode']
type Style = LiveActivityInput['style']

const MODES: ReadonlyArray<readonly [Mode, string, string]> = [
  ['auto', 'Auto', 'Automatic'],
  ['game', 'Game', 'Pin a Game'],
  ['fantasy', 'Fantasy', 'Pin a Matchup'],
  ['off', 'Off', 'Off'],
]

const MODE_HINTS: Record<Mode, string> = {
  auto: 'Shows what matters most right now: a game you have a Prediction or Fantasy starters in (first when it’s close and late), then a game you follow, then your Matchup while its starters play. It switches only when something clearly matters more.',
  game: 'Follows one game from start to final.',
  fantasy: 'Follows one Matchup while its starters play.',
  off: 'Nothing is sent to your phone.',
}

const STYLES: ReadonlyArray<readonly [Style, string]> = [
  ['hero', 'Hero'],
  ['standard', 'Standard'],
  ['ring', 'Ring'],
  ['steps', 'Steps'],
  ['terminal', 'Terminal'],
]

export function LiveActivityScreen() {
  const { data: viewerState, isPending } = useViewer()
  const admin = Boolean(viewerState?.isAdmin)
  return (
    <div className="mx-auto max-w-xl px-4 pb-16">
      <AppHeader />
      <h1 className="mb-4 text-xl font-bold tracking-tight">Live Activity</h1>
      {isPending ? null : !viewerState?.viewer ? (
        <p className="mt-16 text-center text-sm text-muted">Sign in first.</p>
      ) : !admin ? (
        <Notice title="Only for the owner">
          Live Activities go to the owner’s iPhone through their Hark account.
        </Notice>
      ) : (
        <Settings />
      )}
    </div>
  )
}

function Settings() {
  const { query, save, test } = useLiveActivity(true)
  const [draft, setDraft] = useState<Mode | null>(null)
  const view = query.data
  if (!view) {
    if (query.isError)
      return (
        <InlineError
          what="your Live Activity"
          error={query.error}
          onRetry={() => query.refetch()}
        />
      )
    return <RowsSkeleton rows={3} label="Loading your Live Activity" />
  }
  const s = view.settings
  const mode = draft ?? s.mode
  const submit = (patch: Partial<LiveActivityInput>) => {
    const next: LiveActivityInput = { ...s, mode, ...patch }
    // A pinned mode waits until something is picked.
    if (next.mode === 'game' && !next.pinnedGameId) return setDraft('game')
    if (next.mode === 'fantasy' && !next.pinnedLeagueRowId)
      return setDraft('fantasy')
    setDraft(null)
    save.mutate(next)
  }
  return (
    <div className="flex flex-col gap-6">
      {!view.configured && (
        <Notice title="Hark isn’t set up">
          Set the <code>HARK_WEBHOOK_URL</code> secret to your Hark service’s
          webhook. Nothing is sent until it is.
        </Notice>
      )}
      <section>
        <SectionLabel title="Follows" index="L1" />
        <div className="flex flex-col gap-3 rounded-card bg-surface p-4">
          <Segmented
            fill
            label="What the Live Activity follows"
            value={mode}
            options={MODES}
            onChange={(m) =>
              submit({
                mode: m,
                pinnedGameId: m === 'game' ? s.pinnedGameId : null,
                pinnedLeagueRowId: m === 'fantasy' ? s.pinnedLeagueRowId : null,
              })
            }
          />
          <p className="text-xs text-muted">{MODE_HINTS[mode]}</p>
          {mode === 'game' && (
            <Picker
              label="Game"
              value={s.mode === 'game' ? s.pinnedGameId : null}
              options={view.games.map((g) => [
                g.id,
                `${g.label} · ${g.status}`,
              ])}
              empty="No games today"
              onPick={(id) => submit({ mode: 'game', pinnedGameId: id })}
            />
          )}
          {mode === 'fantasy' && (
            <Picker
              label="Matchup"
              value={s.mode === 'fantasy' ? s.pinnedLeagueRowId : null}
              options={view.matchups.map((m) => [m.id, m.label])}
              empty="No Fantasy Matchups"
              onPick={(id) =>
                submit({ mode: 'fantasy', pinnedLeagueRowId: id })
              }
            />
          )}
        </div>
      </section>
      <section>
        <SectionLabel title="Layout" index="L2" />
        <div className="rounded-card bg-surface p-4">
          <Segmented
            fill
            label="Live Activity layout"
            value={s.style}
            options={STYLES}
            onChange={(style) => submit({ style })}
          />
        </div>
      </section>
      {save.isError && (
        <p role="alert" className="text-xs text-negative">
          {save.error instanceof Error ? save.error.message : 'Couldn’t save'}
        </p>
      )}
      <Status view={view} />
      <div className="flex flex-col gap-2">
        <button
          type="button"
          disabled={!view.configured || test.isPending}
          onClick={() => test.mutate()}
          className="key flex h-10 w-full items-center justify-center rounded-control text-3xs font-bold uppercase disabled:opacity-60"
        >
          {test.isPending ? 'Sending…' : 'Send a test activity'}
        </button>
        {test.data && (
          <p role="status" className="text-xs text-muted">
            {test.data.message}
          </p>
        )}
        <p className="text-xs leading-relaxed text-muted">
          Starting an activity alerts your phone; updates are silent. Starts are
          at least a minute apart.
        </p>
      </div>
    </div>
  )
}

function Status({ view }: { view: LiveActivityView }) {
  const { status } = view
  const timeZone = useTimeZone()
  const time = (iso: string) => clockTime(iso, timeZone)
  return (
    <section>
      <SectionLabel title="Now" index="L3" />
      <dl className="grid grid-cols-[7rem_minmax(0,1fr)] gap-x-3 gap-y-2 rounded-card bg-surface p-4 text-sm">
        <dt className="text-muted">Status</dt>
        <dd>{status.message}</dd>
        <dt className="text-muted">Showing</dt>
        <dd>{status.showing ?? '—'}</dd>
        <dt className="text-muted">Last update</dt>
        <dd>{status.lastSentAt ? time(status.lastSentAt) : '—'}</dd>
        {status.lastError && (
          <>
            <dt className="text-muted">Last error</dt>
            <dd className="break-words text-negative">
              {time(status.lastError.at)} · {status.lastError.message}
            </dd>
          </>
        )}
      </dl>
    </section>
  )
}

function Picker({
  label,
  value,
  options,
  empty,
  onPick,
}: {
  label: string
  value: string | null
  options: ReadonlyArray<readonly [string, string]>
  empty: string
  onPick: (id: string) => void
}) {
  if (options.length === 0) return <p className="text-xs text-muted">{empty}</p>
  return (
    <label className="flex items-center gap-3 text-sm">
      <span className="w-20 font-semibold">{label}</span>
      <select
        value={value ?? ''}
        onChange={(e) => e.target.value && onPick(e.target.value)}
        className={cn('well h-10 min-w-0 flex-1 rounded-control px-3')}
      >
        <option value="" disabled>
          Choose…
        </option>
        {options.map(([id, text]) => (
          <option key={id} value={id}>
            {text}
          </option>
        ))}
      </select>
    </label>
  )
}

function Notice({
  title,
  children,
}: {
  title: string
  children: React.ReactNode
}) {
  return (
    <div className="well rounded-card px-4 py-4 text-sm">
      <p className="mb-1 font-semibold">{title}</p>
      <p className="text-muted">{children}</p>
    </div>
  )
}
