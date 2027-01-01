/**
 * Fantasy (CONTEXT.md, "Fantasy league"): connect ESPN with session
 * cookies (a bookmarklet on espn.com, or pasted), then the Viewer's
 * leagues, each with its live Matchup, shown or hidden in the Timeline.
 */

import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { useEffect, useRef, useState } from 'react'
import { MatchupSheet } from './FantasyParts'
import { MatchupHero } from './MatchupHero'
import { SectionHead, SwitchWell } from './Picker'
import { scoreText } from './format'
import { withoutCourt } from './gameState'
import type { EspnConnection, FantasyLeagueView } from '@/lib/fantasy/server'
import { gamesQuery } from '@/lib/timeline/queries'
import { useToday } from '@/lib/timeline/useToday'
import { AppHeader } from '@/components/layout/AppHeader'
import { InlineError, ScreenError } from '@/components/layout/RouteStates'
import { CardSkeleton, RowsSkeleton } from '@/components/layout/Skeleton'
import { GRIP_DOTS, useDragReorder } from '@/components/layout/useDragReorder'
import { LeagueLogo } from '@/components/brand/LeagueLogo'
import { SPORTS } from '@/lib/fantasy/sports'
import {
  useAddFantasyLeague,
  useConnectEspn,
  useConnectSleeper,
  useDisconnectEspn,
  useDisconnectSleeper,
  useEspnConnection,
  useFantasy,
  useFantasyConnected,
  useReorderFantasyLeagues,
  useSetEspnMoves,
  useSetFantasyLeagueEnabled,
  useSleeperConnection,
  useSyncFantasy,
} from '@/lib/fantasy/useFantasy'
import { useViewer } from '@/lib/viewer/useViewer'
import { cn } from '@/lib/utils'

export function FantasyScreen() {
  const { data: viewerState, isPending } = useViewer()
  const { connected, pending } = useFantasyConnected()
  // The same cached reads, for whether either failed.
  const espn = useEspnConnection()
  const sleeper = useSleeperConnection()
  const failed = [espn, sleeper].filter(
    (q) => q.isError && q.data === undefined,
  )
  return (
    <div className="mx-auto max-w-xl px-4 pb-16">
      <AppHeader />
      <h1 className="mb-4 text-xl font-bold tracking-tight">Fantasy</h1>
      {isPending ? null : !viewerState?.viewer ? (
        <p className="mt-16 text-center text-sm text-muted">
          Sign in to connect your fantasy leagues.
        </p>
      ) : failed.length > 0 ? (
        // Not knowing isn't the same as not connected: no Connect buttons.
        <ScreenError
          error={failed[0].error}
          onRetry={() => Promise.all(failed.map((q) => q.refetch()))}
        />
      ) : pending ? (
        <div className="flex flex-col gap-6">
          <RowsSkeleton rows={2} label="Loading your connections" />
          <CardSkeleton />
        </div>
      ) : (
        <div className="flex flex-col gap-6">
          {connected && <Leagues />}
          <Connections />
        </div>
      )}
    </div>
  )
}

/** What goes with an account's leagues, some of it kept nowhere else. */
const LETTING_GO = (name: string) =>
  `Disconnect ${name}? Sportsline deletes its leagues and what only Sportsline kept with them: your Who Has? answers, the moves you made here and your Matchups’ score charts. Connecting again brings back the leagues, not those.`

/** ESPN and Sleeper: each connected or not, connected from right here. */
function Connections() {
  const espn = useEspnConnection()
  const sleeper = useSleeperConnection()
  const sync = useSyncFantasy()
  const disconnectEspn = useDisconnectEspn()
  const disconnectSleeper = useDisconnectSleeper()
  // Until the Viewer picks: ESPN's form when back from its bookmarklet.
  const [chosen, setOpen] = useState<'espn' | 'sleeper' | null | undefined>()
  const [brought, setBrought] = useState<EspnCookies | null>(null)
  // Take what the bookmarklet brought, wipe it from the address bar and
  // history, and show it as a step to confirm.
  useEffect(() => {
    const hash = new URLSearchParams(window.location.hash.slice(1))
    const espnS2 = hash.get('espn_s2')
    const swid = hash.get('swid')
    if (!espnS2 || !swid) return
    history.replaceState(null, '', window.location.pathname)
    setBrought({
      swid: decodeURIComponent(swid),
      espnS2: decodeURIComponent(espnS2),
    })
  }, [])
  // Connected, by this or already: nothing left to ask about.
  const connected = Boolean(espn.data)
  useEffect(() => {
    if (connected) setBrought(null)
  }, [connected])
  const open = chosen === undefined ? (brought ? 'espn' : null) : chosen
  /** Said only when the last sync failed. */
  const failure = (c: { status: 'ok' | 'error'; lastError: string | null }) =>
    c.status === 'error' ? (c.lastError ?? 'Last sync failed') : null
  const rows = [
    {
      key: 'espn' as const,
      name: 'ESPN',
      data: espn.data,
      detail: espn.data ? failure(espn.data) : 'Not connected',
      disconnect: () => {
        if (window.confirm(LETTING_GO('ESPN'))) disconnectEspn.mutate()
      },
    },
    {
      key: 'sleeper' as const,
      name: 'Sleeper',
      data: sleeper.data,
      detail: sleeper.data
        ? [`@${sleeper.data.username}`, failure(sleeper.data)]
            .filter(Boolean)
            .join(' · ')
        : 'Not connected',
      disconnect: () => {
        if (window.confirm(LETTING_GO('Sleeper'))) disconnectSleeper.mutate()
      },
    },
  ]
  return (
    <section>
      <SectionHead title="Connections" index="G2">
        {(espn.data || sleeper.data) && (
          <button
            type="button"
            onClick={() => sync.mutate()}
            disabled={sync.isPending}
            className="key inline-flex h-8 items-center rounded-control px-2.5 text-3xs font-bold uppercase"
          >
            {sync.isPending ? 'Syncing…' : 'Sync now'}
          </button>
        )}
      </SectionHead>
      <ul className="divide-y divide-border rounded-card border border-border bg-surface">
        {rows.map((r) => (
          <li key={r.key}>
            <div className="flex items-center gap-3 px-3 py-2.5 text-sm">
              {r.data?.status === 'error' && (
                <span
                  aria-hidden="true"
                  className="led bg-negative shadow-none"
                />
              )}
              <span className="min-w-0 flex-1">
                <span className="block font-semibold">{r.name}</span>
                {r.detail && (
                  <span className="block truncate text-xs text-muted">
                    {r.detail}
                  </span>
                )}
              </span>
              {r.data ? (
                <button
                  type="button"
                  onClick={r.disconnect}
                  className="min-h-9 rounded-control px-2 text-3xs text-muted uppercase hover:text-foreground"
                >
                  Disconnect
                </button>
              ) : (
                <button
                  type="button"
                  onClick={() => setOpen(open === r.key ? null : r.key)}
                  aria-expanded={open === r.key}
                  className="key inline-flex h-9 items-center rounded-control px-3 text-3xs font-bold uppercase"
                >
                  {open === r.key ? 'Cancel' : 'Connect'}
                </button>
              )}
            </div>
            {open === r.key && !r.data && (
              <div className="border-t border-border px-3 py-3">
                {r.key === 'sleeper' ? (
                  <SleeperForm />
                ) : brought ? (
                  <ConfirmEspn
                    cookies={brought}
                    onCancel={() => {
                      setBrought(null)
                      setOpen('espn')
                    }}
                  />
                ) : (
                  <ConnectForm />
                )}
              </div>
            )}
            {r.key === 'espn' && espn.data && (
              <MovesSwitch on={espn.data.movesEnabled} />
            )}
          </li>
        ))}
      </ul>
    </section>
  )
}

/**
 * Roster moves for ESPN, off until the Viewer opts in (docs/adr/0010):
 * then a league's Players tab can add, drop and claim, each confirmed, and
 * the iPhone app can set a Lineup. The text says all it allows, since it's
 * what the Viewer agrees to.
 */
function MovesSwitch({ on }: { on: boolean }) {
  const set = useSetEspnMoves()
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      disabled={set.isPending}
      onClick={() => set.mutate(!on)}
      className="flex w-full items-center gap-3 border-t border-border px-3 py-2.5 text-left disabled:opacity-60"
    >
      <span className="min-w-0 flex-1">
        <span className="block text-3xs font-bold text-foreground/80 uppercase">
          Roster moves
        </span>
        <span className="block text-xs text-muted">
          Add, drop and claim players, and set your lineup, from Sportsline.
        </span>
        {set.error && (
          <span role="alert" className="block text-xs text-negative">
            {set.error.message}
          </span>
        )}
      </span>
      <SwitchWell on={on} />
    </button>
  )
}

/** Sleeper is public: a username is all it takes. */
function SleeperForm() {
  const connect = useConnectSleeper()
  const [username, setUsername] = useState('')
  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault()
        connect.mutate(username.trim())
      }}
    >
      <label
        className="text-3xs font-bold text-muted uppercase"
        htmlFor="sleeper-username"
      >
        Your Sleeper username
      </label>
      <span className="flex gap-2">
        <input
          id="sleeper-username"
          value={username}
          onChange={(e) => setUsername(e.target.value)}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="username"
          className="well min-w-0 flex-1 rounded-control px-3 py-2 text-sm"
        />
        <button
          type="submit"
          disabled={!username.trim() || connect.isPending}
          className="key key-ink inline-flex h-10 items-center rounded-control px-4 text-3xs font-bold uppercase"
        >
          {connect.isPending ? 'Finding…' : 'Connect'}
        </button>
      </span>
      {connect.error && (
        <p role="alert" className="text-sm text-negative">
          {connect.error.message}
        </p>
      )}
    </form>
  )
}

/** Reads espn.com's two session cookies and brings them back here. */
function bookmarklet(origin: string): string {
  const code = `(()=>{const c={};document.cookie.split('; ').forEach(p=>{const i=p.indexOf('=');c[p.slice(0,i)]=p.slice(i+1)});if(!c.espn_s2||!c.SWID){alert('Sign in to ESPN on this page first, then tap the bookmark again.');return}location.href='${origin}/fantasy#espn_s2='+encodeURIComponent(c.espn_s2)+'&swid='+encodeURIComponent(c.SWID)})()`
  return `javascript:${encodeURIComponent(code)}`
}

interface EspnCookies {
  swid: string
  espnS2: string
}

/** The bookmarklet's last step: the Viewer confirms the account. */
function ConfirmEspn({
  cookies,
  onCancel,
}: {
  cookies: EspnCookies
  onCancel: () => void
}) {
  const connect = useConnectEspn()
  return (
    <div className="flex flex-col gap-3">
      <h2 className="text-sm font-bold">Connect this ESPN account?</h2>
      <p className="text-sm text-muted">
        Only if you just tapped your Sportsline bookmark on espn.com.
      </p>
      <span className="flex gap-2">
        <button
          type="button"
          disabled={connect.isPending}
          onClick={() => connect.mutate(cookies)}
          className="key key-ink inline-flex h-10 items-center rounded-control px-4 text-3xs font-bold uppercase"
        >
          {connect.isPending ? 'Connecting…' : 'Connect'}
        </button>
        <button
          type="button"
          disabled={connect.isPending}
          onClick={onCancel}
          className="key inline-flex h-10 items-center rounded-control px-4 text-3xs font-bold uppercase"
        >
          Don’t connect
        </button>
      </span>
      {connect.error && (
        <p role="alert" className="text-sm text-negative">
          {connect.error.message}
        </p>
      )}
    </div>
  )
}

function ConnectForm() {
  const connect = useConnectEspn()
  const [swid, setSwid] = useState('')
  const [espnS2, setEspnS2] = useState('')
  const [origin, setOrigin] = useState('')
  const link = useRef<HTMLAnchorElement>(null)
  useEffect(() => setOrigin(window.location.origin), [])
  // React drops javascript: hrefs, so the bookmarklet's is set directly.
  useEffect(() => {
    if (link.current && origin)
      link.current.setAttribute('href', bookmarklet(origin))
  }, [origin])
  return (
    <div className="flex flex-col gap-5">
      <section className="well flex flex-col gap-2 rounded-card p-3">
        <h2 className="text-3xs font-bold text-foreground/80 uppercase">
          The easy way
        </h2>
        <ol className="list-decimal space-y-1 pl-5 text-sm text-muted">
          <li>Drag this button to your bookmarks bar:</li>
        </ol>
        <a
          ref={link}
          onClick={(e) => e.preventDefault()}
          className="key key-ink inline-flex h-10 items-center self-start rounded-control px-4 text-3xs font-bold uppercase"
        >
          Sportsline ← ESPN
        </a>
        <ol
          start={2}
          className="list-decimal space-y-1 pl-5 text-sm text-muted"
        >
          <li>Open espn.com, signed in.</li>
          <li>Tap the bookmark. You’ll land back here to connect.</li>
        </ol>
      </section>
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault()
          connect.mutate({ swid: swid.trim(), espnS2: espnS2.trim() })
        }}
      >
        <h2 className="text-3xs font-bold text-foreground/80 uppercase">
          Or paste your cookies
        </h2>
        <p className="text-xs text-muted">
          On espn.com, signed in: your browser’s developer tools → Application
          (Storage) → Cookies → espn.com. Copy SWID and espn_s2.
        </p>
        <label className="flex flex-col gap-1 text-3xs font-bold text-muted uppercase">
          SWID
          <input
            value={swid}
            onChange={(e) => setSwid(e.target.value)}
            autoComplete="off"
            spellCheck={false}
            className="well rounded-control px-3 py-2 font-mono text-sm font-normal tracking-normal text-foreground normal-case"
            placeholder="{8A1C…-…}"
          />
        </label>
        <label className="flex flex-col gap-1 text-3xs font-bold text-muted uppercase">
          espn_s2
          <textarea
            value={espnS2}
            onChange={(e) => setEspnS2(e.target.value)}
            autoComplete="off"
            spellCheck={false}
            rows={4}
            className="well rounded-control px-3 py-2 font-mono text-xs font-normal tracking-normal text-foreground normal-case"
            placeholder="AEB…"
          />
        </label>
        {connect.error && (
          <p role="alert" className="text-sm text-negative">
            {connect.error.message}
          </p>
        )}
        <button
          type="submit"
          disabled={!swid.trim() || !espnS2.trim() || connect.isPending}
          className="key key-ink inline-flex h-11 items-center justify-center rounded-control px-5 text-3xs font-bold uppercase"
        >
          {connect.isPending ? 'Checking with ESPN…' : 'Connect ESPN'}
        </button>
        <p className="text-2xs text-muted">
          These cookies are your ESPN session, so they’re encrypted before
          they’re stored and used to read your leagues (and, only if you turn
          roster moves on, to make your moves and set your lineup). Disconnect
          any time to delete them; signing out of ESPN also ends access.
        </p>
      </form>
    </div>
  )
}

function Leagues() {
  const fantasy = useFantasy()
  const add = useAddFantasyLeague()
  const setEnabled = useSetFantasyLeagueEnabled()
  const [url, setUrl] = useState('')
  const [open, setOpen] = useState<string | null>(null)
  const leagues = fantasy.data ?? []
  const espn = useEspnConnection().data
  // Connected (and not signed out), with none of its leagues here.
  const withoutEspn =
    fantasy.data &&
    espn?.status === 'ok' &&
    !leagues.some((l) => l.provider === 'espn')
      ? espn
      : null
  const selected = leagues.find((l) => l.id === open && l.matchup)
  // The first league with a Matchup on: the screen's hero.
  const hero = leagues.find((l) => l.enabled && l.matchup)
  // Today's Games, for each Player's game state in the Matchup sheet and
  // the hero's Starters in play.
  const today = useToday()
  const games = useQuery({
    ...gamesQuery(today),
    enabled: Boolean(selected ?? hero),
    refetchInterval: selected ? 30_000 : 60_000,
  })
  // A read that's failing is an old one.
  const todays =
    games.isError || games.isPaused
      ? withoutCourt(games.data ?? [])
      : (games.data ?? [])
  return (
    <div className="flex flex-col gap-6">
      {hero && (
        <MatchupHero
          league={hero}
          games={todays}
          onOpen={() => setOpen(hero.id)}
        />
      )}
      <section>
        <SectionHead title="Your leagues" index="G1">
          {leagues.length > 0 && <span>{leagues.length}</span>}
        </SectionHead>
        {fantasy.isPending ? (
          <div className="flex flex-col gap-2">
            <CardSkeleton label="Loading your leagues" />
            <CardSkeleton label="Loading your leagues" />
          </div>
        ) : fantasy.isError && fantasy.data === undefined ? (
          <InlineError
            what="your leagues"
            error={fantasy.error}
            onRetry={() => fantasy.refetch()}
          />
        ) : leagues.length === 0 ? (
          !withoutEspn && <p className="text-sm text-muted">No leagues yet.</p>
        ) : (
          <LeagueList
            leagues={leagues}
            onOpen={setOpen}
            onToggle={(l) =>
              setEnabled.mutate({ id: l.id, enabled: !l.enabled })
            }
          />
        )}
        {withoutEspn && (
          <p className="mt-2 text-sm text-muted">
            {noEspnLeagues(withoutEspn)}
          </p>
        )}
      </section>

      <details className="group">
        <summary className="cursor-pointer list-none text-3xs font-bold text-foreground/80 uppercase underline-offset-4 hover:underline [&::-webkit-details-marker]:hidden">
          <span className="group-open:hidden">+ Add a league by its link</span>
          <span className="hidden group-open:inline">Add a league</span>
        </summary>
        <form
          className="mt-2 flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault()
            add.mutate(url.trim(), { onSuccess: () => setUrl('') })
          }}
        >
          <span className="flex gap-2">
            <input
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              aria-label="League link"
              placeholder="ESPN or Sleeper league link"
              className="well min-w-0 flex-1 rounded-control px-3 py-2 text-sm"
            />
            <button
              type="submit"
              disabled={!url.trim() || add.isPending}
              className="key inline-flex h-10 items-center rounded-control px-4 text-3xs font-bold uppercase"
            >
              {add.isPending ? 'Adding…' : 'Add'}
            </button>
          </span>
          {add.error && (
            <p role="alert" className="text-sm text-negative">
              {add.error.message}
            </p>
          )}
        </form>
      </details>
      {selected && (
        <MatchupSheet
          league={selected}
          games={todays}
          onClose={() => setOpen(null)}
        />
      )}
    </div>
  )
}

/** Why ESPN has none of theirs, as far as it has said. */
function noEspnLeagues(espn: EspnConnection): string {
  switch (espn.profile) {
    case 'none':
      return 'ESPN has no Fantasy profile for the sign-in you connected. If you play on ESPN, connect it again with the account your leagues are on.'
    case 'unread':
      return 'ESPN didn’t answer when we looked for your leagues. We’ll look again within the hour, or you can add one by its link.'
    default:
      return 'ESPN lists no leagues this season for the account you connected. A new one shows up here by itself, or you can add one by its link.'
  }
}

/**
 * The Viewer's leagues, one compact row each, in their order (the
 * Timeline's Fantasy cards follow it): drag the grip to reorder, tap the
 * name for the league's page or the score for the Matchup, Show or Hide in
 * the Timeline.
 */
function LeagueList({
  leagues,
  onOpen,
  onToggle,
}: {
  leagues: ReadonlyArray<FantasyLeagueView>
  onOpen: (id: string) => void
  onToggle: (league: FantasyLeagueView) => void
}) {
  const reorder = useReorderFantasyLeagues()
  const { dragging, active, shift, handle } = useDragReorder(
    leagues.map((l) => l.id),
    (ids) => reorder.mutate(ids),
  )
  return (
    <ol
      className="divide-y divide-border rounded-card border border-border bg-surface"
      aria-label="Your leagues, in order"
    >
      {leagues.map((l, index) => (
        <li
          key={l.id}
          className={cn(
            'relative flex min-h-14 items-center gap-2 bg-surface py-1.5 pr-2 pl-0.5 first:rounded-t-card last:rounded-b-card',
            dragging === l.id
              ? 'panel z-10 rounded-card ring-1 ring-border'
              : active && 'transition-transform duration-150',
          )}
          style={
            active ? { transform: `translateY(${shift(index)}px)` } : undefined
          }
        >
          <button
            type="button"
            aria-label={`Move ${l.name}. Use the arrow keys to reorder.`}
            className="flex h-11 w-8 shrink-0 cursor-grab touch-none items-center select-none justify-center text-muted active:cursor-grabbing"
            {...handle(l.id, index)}
          >
            <svg
              width="14"
              height="20"
              viewBox="0 0 14 20"
              fill="currentColor"
              aria-hidden="true"
            >
              {GRIP_DOTS.map(({ x, y }) => (
                <circle key={`${x}-${y}`} cx={x} cy={y} r="1.6" />
              ))}
            </svg>
          </button>
          <Link
            to="/fantasy/$leagueId"
            params={{ leagueId: l.id }}
            className={cn(
              'flex min-w-0 flex-1 items-center gap-2.5 rounded-control hover:bg-notice',
              !l.enabled && 'opacity-45',
            )}
          >
            <LeagueLogo league={SPORTS[l.sport].league} size={20} />
            <span className="min-w-0 flex-1">
              <span className="block truncate text-sm font-semibold">
                {l.name}
              </span>
              <span
                className={cn(
                  'block truncate text-3xs uppercase',
                  l.lastError ? 'text-negative' : 'text-muted',
                )}
              >
                {l.lastError ??
                  [
                    l.teamName,
                    l.matchup?.mine.record,
                    l.provider === 'sleeper' ? 'Sleeper' : null,
                  ]
                    .filter(Boolean)
                    .join(' · ')}
              </span>
            </span>
          </Link>
          {l.enabled && l.matchup && (
            <button
              type="button"
              onClick={() => onOpen(l.id)}
              aria-label={`${l.name} matchup`}
              className="flex shrink-0 items-center gap-2 rounded-control px-1.5 py-0.5 tabular-nums hover:bg-notice"
            >
              <MatchupScore league={l} />
            </button>
          )}
          <button
            type="button"
            onClick={() => onToggle(l)}
            aria-pressed={l.enabled}
            className={cn(
              'key inline-flex h-8 shrink-0 items-center rounded-control px-2.5 text-3xs font-bold uppercase',
              !l.enabled && 'text-muted',
            )}
          >
            {l.enabled ? 'Hide' : 'Show'}
          </button>
        </li>
      ))}
    </ol>
  )
}

/**
 * "98.4 – 87.2" (or categories "6–3"), the leader's side bold (the
 * Viewer's lit when it leads), with ● ahead, ◐ level, ○ behind.
 */
function MatchupScore({ league }: { league: FantasyLeagueView }) {
  const m = league.matchup!
  const theirs = m.opponent?.score
  const lead =
    theirs === undefined || m.mine.score === theirs
      ? null
      : m.mine.score > theirs
        ? 'mine'
        : 'opponent'
  return (
    <>
      <span className="flex flex-col items-end">
        <span className="text-sm leading-tight">
          <span
            className={cn(
              lead === 'mine' ? 'font-bold text-scoring' : 'text-foreground/75',
            )}
          >
            {scoreText(m, m.mine.score)}
          </span>
          {theirs !== undefined && (
            <>
              <span className="text-muted"> – </span>
              <span
                className={cn(
                  lead === 'opponent' ? 'font-bold' : 'text-foreground/75',
                )}
              >
                {scoreText(m, theirs)}
              </span>
            </>
          )}
        </span>
        <span className="text-3xs leading-tight text-muted uppercase">
          {m.opponent ? `vs ${m.opponent.abbrev}` : 'Bye'}
        </span>
      </span>
      {theirs !== undefined && (
        <span
          aria-hidden="true"
          className={cn('w-3 text-center text-xs', !lead && 'text-muted')}
        >
          {lead === 'mine' ? '●' : lead === 'opponent' ? '○' : '◐'}
        </span>
      )}
    </>
  )
}
