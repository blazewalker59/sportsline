/**
 * Quick lineup (docs/adr/0019): the best Lineup for today, or football's
 * week, from ESPN's roster read as it opens; every move shown first, and
 * nothing sent until Set lineup. And Lineup guard's card, which opens it.
 */

import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { useState } from 'react'
import { headshotOf, pts } from './format'
import type { FantasyLeagueView } from '@/lib/fantasy/server'
import type { LineupChange, LineupEntry } from '@/lib/fantasy/lineup'
import type { QuickPlan } from '@/lib/fantasy/quickLineup'
import { Sheet } from '@/components/chat/Sheet'
import { PlayerAvatar } from '@/components/brand/PlayerAvatar'
import { InlineError } from '@/components/layout/RouteStates'
import { RowsSkeleton } from '@/components/layout/Skeleton'
import { Meter } from '@/components/signal/Meter'
import { useNow } from '@/components/timeline/format'
import { isOut } from '@/lib/fantasy/best'
import { isGuarded } from '@/lib/fantasy/guard'
import { aSlot, leftText, quickPlan } from '@/lib/fantasy/quickLineup'
import { lineupChangeQuery, lineupQuery } from '@/lib/fantasy/queries'
import { useSetLineup } from '@/lib/fantasy/useFantasy'
import { shortNames } from '@/lib/liveCard/legs'
import { clockTime, formatInstant } from '@/lib/time/format'
import { useTimeZone } from '@/lib/time/useTimeZone'
import { UserError } from '@/lib/userError'
import { cn } from '@/lib/utils'

const HOUR = 3_600_000
const KEY =
  'key inline-flex min-h-9 items-center justify-center rounded-control px-3 text-3xs font-bold whitespace-nowrap uppercase'
const WIDE =
  'key key-ink inline-flex min-h-11 items-center justify-center rounded-control px-4 text-3xs font-bold uppercase'
const LIST =
  'divide-y divide-border overflow-hidden rounded-card border border-border bg-surface'

/** Leagues whose Lineup can be set from here. */
export const hasQuickLineup = (l: FantasyLeagueView) =>
  l.provider === 'espn' && isGuarded(l.matchup?.scoringType)

/** "PHI vs CLE 7:30 PM". */
function gameText(p: LineupEntry, timeZone: string | null, week: boolean) {
  const g = p.games?.[0]
  if (!g) return p.teamAbbrev ?? ''
  const at = g.tbd
    ? 'TBD'
    : formatInstant(g.startsAt, timeZone, {
        ...(week && { weekday: 'short' }),
        hour: 'numeric',
        minute: '2-digit',
      })
  const who = g.opponent && `${g.home ? 'vs' : '@'} ${g.opponent}`
  return [p.teamAbbrev, who, at].filter(Boolean).join(' ')
}

const worth = (p: LineupEntry) =>
  p.projected != null
    ? `${pts(p.projected)} proj`
    : p.average != null
      ? `${pts(p.average)} avg`
      : null

function dayText(
  period: { period: number; date: string | null },
  week: boolean,
) {
  if (!period.date) return week ? `Week ${period.period}` : 'Today'
  return formatInstant(`${period.date}T12:00:00Z`, 'UTC', {
    weekday: 'long',
    month: 'long',
    day: 'numeric',
  })
}

const Out = () => <span className="font-semibold text-negative">Out</span>

export function QuickLineupSheet({
  league,
  onClose,
}: {
  league: FantasyLeagueView
  onClose: () => void
}) {
  // What was confirmed stays on screen as it was, whatever's read since.
  const [sent, setSent] = useState<{ id: string; plan: QuickPlan } | null>(null)
  const lineup = useQuery({ ...lineupQuery(league.id), enabled: sent === null })
  const [ids] = useState(() => new Map<string, string>())
  const set = useSetLineup(league.id)
  const now = useNow()
  const timeZone = useTimeZone()
  const unsettled =
    set.data?.status === 'unknown' || set.data?.status === 'sending'
  const later = useQuery({
    ...lineupChangeQuery(league.id, sent?.id ?? ''),
    enabled: unsettled,
  })
  const result: LineupChange | undefined = later.data ?? set.data
  const data = lineup.data
  const owned = new Map(
    (league.matchup?.mine.lineup ?? []).flatMap((p) =>
      p.owned === undefined ? [] : [[p.espnId, p.owned] as const],
    ),
  )
  const plan =
    sent?.plan ?? (data && now !== null ? quickPlan(data, owned, now) : null)
  const week = league.sport === 'football'

  const confirm = () => {
    if (!data || !plan?.moves || set.isPending) return
    // One id a change: sent again after no answer, it's never made twice.
    const key = JSON.stringify([data.revision, plan.landsOn, plan.moves])
    const id = ids.get(key) ?? crypto.randomUUID()
    ids.set(key, id)
    setSent({ id, plan })
    set.mutate(
      {
        changeId: id,
        period: data.period.period,
        revision: data.revision,
        landsOn: plan.landsOn,
        moves: plan.moves,
      },
      {
        onError: (error) => {
          // Nothing was sent: it's read again, to be looked at again.
          if (error instanceof UserError) setSent(null)
        },
      },
    )
  }

  const several =
    (plan?.lines.filter((l) => isOut(l.takes?.injury)).length ?? 0) > 1
  // With several, who's out is named by who takes their place.
  const taken = new Set(plan?.lines.map((l) => l.takes?.espnId))
  const lines = (plan?.lines ?? []).filter(
    (l) => !several || l.to !== 'BN' || !taken.has(l.player.espnId),
  )
  const status = !result
    ? set.isPending
      ? 'Setting…'
      : null
    : result.status === 'done'
      ? 'Set'
      : result.status === 'refused'
        ? 'Not set'
        : 'Checking…'
  const readOnly = data?.readOnlyReason
  return (
    <Sheet title="Quick lineup" onClose={onClose}>
      <p className="-mt-2 text-sm text-muted">{league.name}</p>
      {lineup.isError && !data ? (
        <InlineError
          what="your lineup"
          error={lineup.error}
          onRetry={() => lineup.refetch()}
        />
      ) : data === null ? (
        <p className="text-sm text-muted">League not found.</p>
      ) : !data || !plan || now === null ? (
        <RowsSkeleton rows={2} label="Loading your lineup" />
      ) : readOnly === 'moves_off' ? (
        <>
          <Guarded league={league} />
          <Link to="/fantasy" className={WIDE}>
            Turn on roster moves
          </Link>
        </>
      ) : plan.moves === null ? (
        <p className="text-sm text-muted">No schedule from ESPN.</p>
      ) : (
        <>
          {plan.locksAt && !result && (
            <LockClock at={plan.locksAt} now={now} timeZone={timeZone} />
          )}
          {plan.lines.length > 0 ? (
            <section className="flex flex-col gap-2">
              <div className="flex items-baseline justify-between gap-3">
                <h2 className="font-semibold">{dayText(data.period, week)}</h2>
                <span
                  role={status ? 'status' : undefined}
                  className={cn(
                    'shrink-0 text-sm font-semibold tabular-nums',
                    status === 'Set'
                      ? 'text-positive'
                      : status === 'Not set'
                        ? 'text-negative'
                        : 'text-muted',
                  )}
                >
                  {status ?? playingText(plan)}
                </span>
              </div>
              <ul className={LIST}>
                {lines.map((l) => (
                  <Row
                    key={l.player.espnId}
                    league={league}
                    player={l.player}
                    sub={
                      several && l.takes ? (
                        <>
                          for {shortNames([l.takes.name])[0]}
                          {isOut(l.takes.injury) && (
                            <>
                              , <Out />
                            </>
                          )}
                        </>
                      ) : (
                        <>
                          {isOut(l.player.injury) && (
                            <>
                              <Out />{' '}
                            </>
                          )}
                          {gameText(l.player, timeZone, week)}
                          {l.comesIn && worth(l.player) && (
                            <> · {worth(l.player)}</>
                          )}
                        </>
                      )
                    }
                  >
                    <span
                      className={cn(
                        'shrink-0 text-sm font-semibold',
                        l.comesIn ? 'text-positive' : 'text-muted',
                      )}
                    >
                      {l.from} → {l.to}
                    </span>
                  </Row>
                ))}
              </ul>
            </section>
          ) : plan.open.length === 0 ? (
            <p role="status" className="font-semibold">
              Already set
            </p>
          ) : null}
          {plan.open.length > 0 && !result && (
            <Open league={league} plan={plan} timeZone={timeZone} />
          )}
          {result?.status === 'refused' && result.reason && (
            <p role="alert" className="text-sm text-negative">
              {result.reason}
            </p>
          )}
          {unsettled && result?.status === 'unknown' && (
            <p role="status" className="text-sm">
              No answer from ESPN. It may have gone through.
            </p>
          )}
          {set.error && (
            <p role="alert" className="text-sm text-negative">
              {set.error instanceof UserError
                ? set.error.message
                : 'No answer. Try again.'}
            </p>
          )}
          {plan.lines.length > 0 && !result && (
            <>
              <p className="text-sm font-semibold">
                {week ? 'Takes effect this week' : 'Takes effect today'}
              </p>
              <button
                type="button"
                disabled={set.isPending}
                onClick={confirm}
                className={WIDE}
              >
                {set.isPending ? 'Setting…' : 'Set lineup'}
              </button>
            </>
          )}
        </>
      )}
    </Sheet>
  )
}

const playingText = ({ playing: { was, will } }: QuickPlan) =>
  was === will ? `${will} playing` : `${was} → ${will} playing`

function LockClock({
  at,
  now,
  timeZone,
}: {
  at: string
  now: number
  timeZone: string | null
}) {
  const left = Date.parse(at) - now
  return (
    <div className="well flex flex-col gap-2 rounded-card px-3.5 py-3">
      <div className="flex items-center justify-between gap-3">
        <span className="text-3xs text-muted uppercase">
          Locks {clockTime(at, timeZone)}
        </span>
        <span className="text-xl font-bold tracking-tight tabular-nums">
          {leftText(left)}
        </span>
      </div>
      <Meter value={left / HOUR} segments={30} label="Time left" thin plain />
    </div>
  )
}

function Row({
  league,
  player,
  sub,
  children,
}: {
  league: FantasyLeagueView
  player: Pick<LineupEntry, 'name' | 'espnId' | 'headshot'>
  sub: React.ReactNode
  children?: React.ReactNode
}) {
  return (
    <li className="flex min-h-14 items-center gap-2.5 px-3 py-2">
      <PlayerAvatar
        name={player.name}
        headshotUrl={headshotOf(league.sport, player)}
        size={36}
      />
      <span className="min-w-0 flex-1">
        <span className="block text-sm font-semibold break-words">
          {player.name}
        </span>
        <span className="block text-xs text-muted tabular-nums">{sub}</span>
      </span>
      {children}
    </li>
  )
}

/** Who's out with no one to replace them, and where to find someone. */
function Open({
  league,
  plan,
  timeZone,
}: {
  league: FantasyLeagueView
  plan: QuickPlan
  timeZone: string | null
}) {
  const week = league.sport === 'football'
  const alone = plan.bench.length > 0
  const find = (slot: string, className: string) => (
    <Link
      to="/fantasy/$leagueId"
      params={{ leagueId: league.id }}
      search={{ tab: 'players', position: slot }}
      className={className}
    >
      Find {aSlot(slot)}
    </Link>
  )
  return (
    <>
      <section className="flex flex-col gap-2">
        {plan.lines.length > 0 && (
          <h2 className="text-3xs font-bold uppercase">Still open</h2>
        )}
        <ul className={LIST}>
          {plan.open.map((o) => (
            <Row
              key={o.player.espnId}
              league={league}
              player={o.player}
              sub={
                <>
                  <Out /> {gameText(o.player, timeZone, week)}
                </>
              }
            >
              {alone ? (
                <span className="text-sm font-semibold text-muted">
                  {o.slot}
                </span>
              ) : (
                find(o.slot, KEY)
              )}
            </Row>
          ))}
        </ul>
      </section>
      {alone && (
        <section className="flex flex-col gap-2">
          <h2 className="font-semibold">No one on your bench can start</h2>
          <ul className={LIST}>
            {plan.bench.map(({ player, why }) => (
              <li
                key={player.espnId}
                className="flex min-h-12 items-center gap-2.5 px-3 py-1.5 text-sm font-semibold text-muted"
              >
                <PlayerAvatar
                  name={player.name}
                  headshotUrl={headshotOf(league.sport, player)}
                  size={28}
                />
                <span className="min-w-0 flex-1 break-words">
                  {player.name}
                </span>
                <span
                  className={cn('shrink-0', why === 'Out' && 'text-negative')}
                >
                  {why}
                </span>
              </li>
            ))}
          </ul>
          {find(plan.open[0].slot, WIDE)}
        </section>
      )}
    </>
  )
}

/** What the last sync found, where the Lineup can't be set from here. */
function Guarded({ league }: { league: FantasyLeagueView }) {
  if (!league.guard) return null
  return (
    <ul className={LIST}>
      {league.guard.out.map((o) => (
        <Row
          key={o.espnId}
          league={league}
          player={o}
          sub={
            <>
              <Out />
              {o.in && <> · {o.in.name} can start</>}
            </>
          }
        >
          <span className="text-sm font-semibold text-muted">{o.slot}</span>
        </Row>
      ))}
    </ul>
  )
}

/**
 * Lineup guard, for each league with a Starter who's out: whether or not
 * the Alert came. `onMatchup` opens a league that can't be set from here.
 */
export function GuardCards({
  leagues,
  onQuick,
  onMatchup,
}: {
  leagues: ReadonlyArray<FantasyLeagueView>
  onQuick: (leagueId: string) => void
  onMatchup: (leagueId: string) => void
}) {
  const now = useNow()
  const timeZone = useTimeZone()
  if (now === null) return null
  const shown = leagues.flatMap((league) =>
    league.guard && Date.parse(league.guard.locksAt) > now
      ? [{ league, guard: league.guard }]
      : [],
  )
  if (shown.length === 0) return null
  return (
    <ul aria-label="Out" className="mb-3 flex flex-col gap-2">
      {shown.map(({ league, guard }) => {
        const [first] = guard.out
        const face =
          league.matchup?.mine.lineup.find((p) => p.espnId === first.espnId) ??
          first
        const left = Date.parse(guard.locksAt) - now
        const quick = hasQuickLineup(league)
        return (
          <li
            key={league.id}
            className="flex items-center gap-2.5 rounded-card border border-foreground bg-surface p-3"
          >
            <PlayerAvatar
              name={first.name}
              headshotUrl={headshotOf(league.sport, face)}
              size={36}
            />
            <span className="min-w-0 flex-1">
              <span className="block text-sm font-semibold break-words">
                {guard.out.length > 1 ? (
                  <>
                    {guard.out.length} starters <Out />
                  </>
                ) : (
                  <>
                    {first.name} <Out />
                  </>
                )}
              </span>
              <span className="block text-xs text-muted tabular-nums">
                {leagues.length > 1 && `${league.name} · `}
                {left < HOUR
                  ? `Locks in ${leftText(left)}`
                  : `Locks ${clockTime(guard.locksAt, timeZone)}`}
              </span>
            </span>
            <button
              type="button"
              onClick={() => (quick ? onQuick : onMatchup)(league.id)}
              className={KEY}
            >
              {quick ? 'Quick lineup' : 'Matchup'}
            </button>
          </li>
        )
      })}
    </ul>
  )
}
