/**
 * Need (CONTEXT.md): Game by live Game, what the Viewer's Predictions and
 * Fantasy Matchups still need. Every figure and word comes from the server
 * (lib/outlook/outlook.ts); this only draws them.
 */

import { useState } from 'react'
import type {
  Outlook,
  OutlookConflict,
  OutlookGame,
  OutlookLine,
} from '@/lib/outlook/server'
import type { GameSummary, TeamRef } from '@/lib/model/timeline'
import { PlayerAvatar } from '@/components/brand/PlayerAvatar'
import { TeamLogo } from '@/components/brand/TeamMark'
import { Sheet } from '@/components/chat/Sheet'
import { InlineError } from '@/components/layout/RouteStates'
import { money } from '@/components/predictions/PredictionParts'
import { Meter } from '@/components/signal/Meter'
import { Num } from '@/components/signal/Num'
import { SectionLabel } from '@/components/signal/Section'
import { useNow } from '@/components/timeline/format'
import { gameStatusLabel } from '@/components/timeline/gameStatus'
import { LABEL, LED_LIVE } from '@/components/timeline/signalClasses'
import { clockTime } from '@/lib/time/format'
import { useTimeZone } from '@/lib/time/useTimeZone'
import { isLiveGame } from '@/lib/timeline/stakes'
import { cn } from '@/lib/utils'

/** A Game's block shows this many lines; its own page has them all. */
const LINES = 3

/** What tapping things here opens. */
export interface OutlookOpens {
  game: (gameId: string) => void
  prediction: (id: string) => void
  matchup: (leagueId: string) => void
}

const CARD = 'overflow-hidden rounded-card border border-border bg-surface'
const ROW = 'border-t border-border first:border-t-0'

/** "8m ago", "2h ago": beside anything that's no longer now. */
function Age({ since }: { since: string }) {
  const now = useNow()
  if (now === null) return null
  const minutes = Math.max(1, Math.floor((now - Date.parse(since)) / 60_000))
  return (
    <span className="font-label text-3xs font-normal whitespace-nowrap text-muted">
      {minutes < 60
        ? `${minutes}m ago`
        : minutes < 48 * 60
          ? `${Math.floor(minutes / 60)}h ago`
          : `${Math.floor(minutes / 1440)}d ago`}
    </span>
  )
}

/** The board under Need: what it's all for, then each live Game. */
export function OutlookBoard({
  outlook,
  games,
  opens,
  connected,
  error,
  onRetry,
}: {
  /** Undefined until it's read. */
  outlook: Outlook | undefined
  /** The day's Games, live: their scores and clocks. */
  games: ReadonlyArray<GameSummary>
  opens: OutlookOpens
  /** Plays are arriving: without them this is only as good as its time. */
  connected: boolean
  error: unknown
  onRetry: () => Promise<unknown>
}) {
  if (!outlook)
    return error ? (
      <InlineError what="what you need" error={error} onRetry={onRetry} />
    ) : (
      <div role="status" aria-label="Loading" className="flex flex-col gap-3">
        {[64, 160, 120].map((h) => (
          <div
            key={h}
            className="animate-pulse rounded-card bg-surface"
            style={{ height: h }}
          />
        ))}
      </div>
    )
  const byId = new Map(games.map((g) => [g.id, g]))
  const old = Boolean(error) || !connected
  const shown = outlook.games.flatMap((o) => {
    const game = byId.get(o.gameId)
    // It ended since this was read: it leaves with the next read.
    return game && isLiveGame(game) ? [{ o, game }] : []
  })
  return (
    <div data-outlook="" className="flex flex-col gap-3">
      {old && (
        <p role="status" className="px-1 text-xs text-muted">
          <Age since={outlook.asOf} />
        </p>
      )}
      {shown.length > 0 ? (
        <>
          <StakesStrip stakes={outlook.stakes} opens={opens} />
          {shown.map(({ o, game }) => (
            <GameBlock
              key={o.gameId}
              outlook={o}
              game={game}
              old={old}
              opens={opens}
            />
          ))}
        </>
      ) : (
        <>
          <p
            role="status"
            className="well rounded-card px-4 py-5 text-center font-semibold"
          >
            Nothing at stake
          </p>
          <NextUp next={outlook.next} games={byId} opens={opens} />
        </>
      )}
    </div>
  )
}

/** What the Games below are for, each as it stands overall. */
function StakesStrip({
  stakes,
  opens,
}: {
  stakes: Outlook['stakes']
  opens: OutlookOpens
}) {
  return (
    <ul
      aria-label="At stake"
      data-no-swipe=""
      className="well rail flex rounded-card [scrollbar-width:none]"
    >
      {stakes.map((s) => (
        <li key={`${s.kind}:${s.id}`} className="min-w-28 flex-1">
          <button
            type="button"
            onClick={() =>
              s.kind === 'prediction'
                ? opens.prediction(s.id)
                : opens.matchup(s.id)
            }
            className="flex w-full flex-col gap-1 px-3.5 py-3 text-left"
          >
            <span className={cn('block max-w-40 truncate', LABEL)}>
              {s.label}
            </span>
            <span
              className={cn(
                'flex items-baseline gap-1.5 leading-none font-bold whitespace-nowrap tabular-nums',
                s.staleSince && 'text-muted',
              )}
            >
              {s.value ?? '—'}
              {s.staleSince && <Age since={s.staleSince} />}
            </span>
          </button>
        </li>
      ))}
    </ul>
  )
}

function GameBlock({
  outlook: o,
  game: g,
  old,
  opens,
}: {
  outlook: OutlookGame
  game: GameSummary
  old: boolean
  opens: OutlookOpens
}) {
  const timeZone = useTimeZone()
  const [conflict, setConflict] = useState<string | null>(null)
  const status = gameStatusLabel(g, timeZone)
  const now = g.status === 'live' && !o.staleSince && !old
  return (
    <section
      data-outlook-game={g.id}
      aria-label={`${g.awayTeam.abbreviation} at ${g.homeTeam.abbreviation}`}
      className={cn(CARD, 'relative')}
    >
      <button
        type="button"
        onClick={() => opens.game(g.id)}
        aria-label={`${g.awayTeam.abbreviation} ${g.score.away}, ${g.homeTeam.abbreviation} ${g.score.home}, ${status}. Open the game`}
        // The whole block opens the Game; a conflict's own key sits over it.
        className="flex min-h-11 w-full items-center gap-4 px-3 py-2 text-left after:absolute after:inset-0"
      >
        {(['away', 'home'] as const).map((side) => {
          const team = side === 'away' ? g.awayTeam : g.homeTeam
          const other = g.score[side === 'away' ? 'home' : 'away']
          return (
            <span
              key={side}
              className={cn(
                'flex items-center gap-1.5 text-sm font-semibold',
                g.score[side] < other && 'text-muted',
              )}
            >
              <TeamLogo team={team} size={18} />
              {team.abbreviation}
              <Num className="text-xl">{g.score[side]}</Num>
            </span>
          )
        })}
        <span
          className={cn(
            'ml-auto flex items-center gap-1.5 font-label text-3xs whitespace-nowrap uppercase',
            now ? 'text-live' : 'text-muted',
          )}
        >
          {now && <span aria-hidden="true" className={LED_LIVE} />}
          {status}
          {o.staleSince && <Age since={o.staleSince} />}
        </span>
      </button>
      {o.lines.length > 0 && (
        <ul className="border-t border-border">
          {o.lines.slice(0, LINES).map((l) => (
            <Line key={l.id} line={l} game={g} onConflict={setConflict} />
          ))}
        </ul>
      )}
      {o.matchups.map((m) => (
        <p
          key={m.leagueId}
          className="flex items-baseline justify-between gap-3 border-t border-border bg-background px-3 py-2.5"
        >
          <span className={cn('min-w-0 truncate', LABEL)}>{m.name}</span>
          <Score mine={m.mine} opponent={m.opponent} since={m.staleSince} />
        </p>
      ))}
      <ConflictSheet
        conflict={o.conflicts.find((c) => c.id === conflict) ?? null}
        game={g}
        opens={opens}
        onClose={() => setConflict(null)}
      />
    </section>
  )
}

/** The Viewer's in ink, the other side's quiet. */
function Score({
  mine,
  opponent,
  since = null,
}: {
  mine: string
  opponent: string | null
  since?: string | null
}) {
  return (
    <span className="flex items-baseline gap-1.5 text-sm whitespace-nowrap tabular-nums">
      {since && <Age since={since} />}
      <span>
        <b className={cn('font-bold', since && 'text-muted')}>{mine}</b>
        {opponent !== null && (
          <span className="font-semibold text-muted"> – {opponent}</span>
        )}
      </span>
    </span>
  )
}

const teamOf = (g: GameSummary, id: string | null): TeamRef | null =>
  id === g.awayTeam.id ? g.awayTeam : id === g.homeTeam.id ? g.homeTeam : null

/** A Player's face, a Team's logo, or an empty square for the Game itself. */
function SubjectMark({
  subject,
  name,
  game,
}: {
  subject: OutlookLine['subject']
  name: string
  game: GameSummary | undefined
}) {
  const team = game ? teamOf(game, subject.teamId) : null
  return (
    <span
      aria-hidden="true"
      className="flex size-8 shrink-0 items-center justify-center"
    >
      {subject.kind === 'player' ? (
        <PlayerAvatar
          name={subject.name ?? name}
          headshotUrl={subject.headshotUrl}
          size={32}
        />
      ) : team ? (
        <TeamLogo team={team} size={22} />
      ) : (
        <span className="size-5 rounded-[6px] border border-border" />
      )}
    </span>
  )
}

/** Opens both sides of a conflict. Over the block's own button. */
function ConflictKey({ onOpen }: { onOpen: () => void }) {
  return (
    <button
      type="button"
      onClick={onOpen}
      // The tag is small; the finger's target around it isn't.
      className="relative z-[1] -my-3 inline-flex min-h-11 items-center align-middle"
    >
      <span className="rounded-[6px] bg-foreground px-1.5 py-0.5 font-label text-[10px] leading-4 font-bold text-background uppercase">
        Conflict
      </span>
    </button>
  )
}

function Figure({ figure, detail }: Pick<OutlookLine, 'figure' | 'detail'>) {
  return (
    <span className="ml-auto flex shrink-0 flex-col items-end text-right whitespace-nowrap tabular-nums">
      {figure && <b className="leading-snug font-bold">{figure}</b>}
      {detail && <span className="text-xs text-muted">{detail}</span>}
    </span>
  )
}

function Line({
  line: l,
  game,
  onConflict,
}: {
  line: OutlookLine
  game: GameSummary
  onConflict: (id: string) => void
}) {
  return (
    <li className={cn('flex items-center gap-2.5 px-3 py-2', ROW)}>
      <SubjectMark subject={l.subject} name={l.title} game={game} />
      <span className="flex min-w-0 flex-col">
        <span className="flex min-w-0 items-center gap-2 leading-snug font-semibold">
          <span className="truncate">{l.title}</span>
          {l.conflict && <ConflictKey onOpen={() => onConflict(l.conflict!)} />}
        </span>
        <span className="truncate text-xs text-muted">{l.note}</span>
      </span>
      <Figure figure={l.figure} detail={l.detail} />
    </li>
  )
}

function NextUp({
  next,
  games,
  opens,
}: {
  next: Outlook['next']
  games: ReadonlyMap<string, GameSummary>
  opens: OutlookOpens
}) {
  const timeZone = useTimeZone()
  if (next.length === 0) return null
  return (
    <section>
      <SectionLabel title="Next" />
      <ul className={CARD}>
        {next.map((n) => (
          <li key={`${n.gameId}:${n.title}`} className={ROW}>
            <button
              type="button"
              onClick={() => opens.game(n.gameId)}
              className="flex w-full items-center gap-2.5 px-3 py-2.5 text-left"
            >
              <SubjectMark
                subject={n.subject}
                name={n.title}
                game={games.get(n.gameId)}
              />
              <span className="flex min-w-0 flex-col">
                <span className="truncate leading-snug font-semibold">
                  {n.title}
                </span>
                <span className="truncate text-xs text-muted">{n.note}</span>
              </span>
              <span className="ml-auto shrink-0 font-semibold text-muted tabular-nums">
                {clockTime(n.startsAt, timeZone)}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  )
}

// ─── One Game ─────────────────────────────────────────────────────────────

/** One Game's bets and fantasy together: every Leg, every Starter. */
export function OutlookGameDetail({
  outlook: o,
  game,
  opens,
}: {
  outlook: OutlookGame
  game: GameSummary
  opens: OutlookOpens
}) {
  const [conflict, setConflict] = useState<string | null>(null)
  return (
    <div data-outlook-detail={o.gameId} className="mb-4 flex flex-col gap-3">
      {o.predictions.map((p) => (
        <section key={p.id} aria-label={p.label} className={CARD}>
          <button
            type="button"
            onClick={() => opens.prediction(p.id)}
            className="flex min-h-11 w-full items-center justify-between gap-3 px-3 text-3xs uppercase"
          >
            <span className="font-label font-bold">{p.label}</span>
            <span className="flex items-baseline gap-1.5 font-label text-muted tabular-nums">
              {p.staleSince && <Age since={p.staleSince} />}
              {[p.chance, `Pays ${money(p.pays)}`].filter(Boolean).join(' · ')}
            </span>
          </button>
          <ul className="border-t border-border">
            {p.legs.map((l) => (
              <li key={l.id} className={cn('flex gap-2.5 px-3 py-2.5', ROW)}>
                <SubjectMark subject={l.subject} name={l.title} game={game} />
                <span className="flex min-w-0 flex-1 flex-col justify-center">
                  <span className="flex items-center gap-2">
                    <span className="flex min-w-0 flex-col">
                      <span className="flex min-w-0 flex-wrap items-center gap-x-2 leading-snug font-semibold">
                        <span className="min-w-0">{l.title}</span>
                        {l.conflict && (
                          <ConflictKey onOpen={() => setConflict(l.conflict)} />
                        )}
                      </span>
                      {l.note && (
                        <span className="truncate text-xs text-muted">
                          {l.note}
                        </span>
                      )}
                    </span>
                    <Figure figure={l.figure} detail={l.detail} />
                  </span>
                  {l.share !== null && (
                    <Meter
                      thin
                      value={l.share}
                      segments={20}
                      label={`${l.title}: ${l.detail ?? ''}`}
                      className="mt-2"
                    />
                  )}
                </span>
              </li>
            ))}
          </ul>
        </section>
      ))}
      {o.matchups.map((m) => (
        <section key={m.leagueId} aria-label={m.name} className={CARD}>
          <button
            type="button"
            onClick={() => opens.matchup(m.leagueId)}
            className="flex min-h-11 w-full items-center justify-between gap-3 px-3"
          >
            <span className="min-w-0 truncate font-label text-3xs font-bold uppercase">
              {m.name}
            </span>
            <Score mine={m.mine} opponent={m.opponent} since={m.staleSince} />
          </button>
          {m.categories.length > 0 && (
            <ul className="border-t border-border">
              {m.categories.map((c) => (
                <li
                  key={c.label}
                  className={cn('flex items-center px-3 py-2', ROW)}
                >
                  <span className="flex flex-col">
                    <b className="font-semibold">{c.label}</b>
                    <span className="text-xs text-muted tabular-nums">
                      {c.score}
                    </span>
                  </span>
                  <Figure figure={c.figure} detail={c.detail} />
                </li>
              ))}
            </ul>
          )}
          <StarterRows matchup={m} />
        </section>
      ))}
      <ConflictSheet
        conflict={o.conflicts.find((c) => c.id === conflict) ?? null}
        game={game}
        opens={opens}
        onClose={() => setConflict(null)}
      />
    </div>
  )
}

/** The Viewer's Starters down the left, the opponent's down the right. */
function StarterRows({
  matchup: m,
}: {
  matchup: OutlookGame['matchups'][number]
}) {
  const lines = m.scoring === 'categories'
  const cell = (
    s: (typeof m.myStarters)[number] | undefined,
    theirs: boolean,
  ) =>
    s && (
      <span
        className={cn(
          'flex min-w-0 flex-1 gap-x-3',
          lines ? 'flex-col' : 'items-baseline justify-between',
          theirs && (lines ? 'items-end text-right' : 'flex-row-reverse'),
          theirs && 'text-muted',
        )}
      >
        <span className="max-w-full truncate font-semibold">{s.name}</span>
        <span
          className={cn(
            'tabular-nums',
            lines ? 'text-xs text-muted' : 'font-semibold',
          )}
        >
          {s.value}
        </span>
      </span>
    )
  return (
    <ul className="border-t border-border text-sm">
      {Array.from(
        { length: Math.max(m.myStarters.length, m.theirStarters.length) },
        (_, i) => (
          <li key={i} className={cn('flex px-3 py-2', ROW)}>
            <span className="flex w-1/2 border-r border-border pr-3">
              {cell(m.myStarters[i], false)}
            </span>
            <span className="flex w-1/2 pl-3">
              {cell(m.theirStarters[i], true)}
            </span>
          </li>
        ),
      )}
    </ul>
  )
}

// ─── A conflict ───────────────────────────────────────────────────────────

/** Both sides of it, and the way into each. */
function ConflictSheet({
  conflict: c,
  game: g,
  opens,
  onClose,
}: {
  conflict: OutlookConflict | null
  game: GameSummary
  opens: OutlookOpens
  onClose: () => void
}) {
  const timeZone = useTimeZone()
  if (!c) return null
  const go = (open: () => void) => () => {
    onClose()
    open()
  }
  const side = (label: string, figure: string, detail: string | null) => (
    <div className="well flex min-w-0 flex-1 flex-col gap-2 rounded-card px-3.5 py-3">
      <span className={LABEL}>{label}</span>
      <Num className="text-2xl [overflow-wrap:anywhere]">{figure}</Num>
      {detail && <span className="truncate text-xs text-muted">{detail}</span>}
    </div>
  )
  const row =
    'flex w-full items-center justify-between gap-3 px-3 py-2.5 text-left'
  return (
    <Sheet title={c.name} onClose={onClose}>
      <p className="-mt-2 text-sm text-muted">
        {`${g.awayTeam.abbreviation} @ ${g.homeTeam.abbreviation} · ${gameStatusLabel(g, timeZone)}`}
      </p>
      <div className="flex gap-2">
        {side(c.need.label, c.need.figure ?? '—', c.need.detail)}
        {side(c.starter.label, c.starter.value, c.starter.detail)}
      </div>
      <ul className={CARD}>
        {c.predictions.map((p) => (
          <li key={p.id} className={ROW}>
            <button
              type="button"
              onClick={go(() => opens.prediction(p.id))}
              className={row}
            >
              <span className="flex min-w-0 flex-col">
                <b className="truncate font-semibold">{p.title}</b>
                <span className="text-xs text-muted tabular-nums">
                  {[`${money(p.cost)} in`, p.chance]
                    .filter(Boolean)
                    .join(' · ')}
                </span>
              </span>
              <span className="shrink-0 font-semibold tabular-nums">
                Pays {money(p.pays)}
              </span>
            </button>
          </li>
        ))}
        {c.matchups.map((m) => (
          <li key={m.leagueId} className={ROW}>
            <button
              type="button"
              onClick={go(() => opens.matchup(m.leagueId))}
              className={row}
            >
              <span className="flex min-w-0 flex-col">
                <b className="truncate font-semibold">{m.name}</b>
                <span className="text-xs text-muted">
                  {`${m.myPlaying} yours in play · ${m.theirPlaying} theirs`}
                </span>
              </span>
              <Score mine={m.mine} opponent={m.opponent} />
            </button>
          </li>
        ))}
      </ul>
      <div className="flex gap-2">
        <button
          type="button"
          onClick={go(() => opens.prediction(c.predictions[0].id))}
          className="key min-h-11 flex-1 rounded-control font-semibold"
        >
          Prediction
        </button>
        <button
          type="button"
          onClick={go(() => opens.matchup(c.matchups[0].leagueId))}
          className="key min-h-11 flex-1 rounded-control font-semibold"
        >
          Matchup
        </button>
      </div>
    </Sheet>
  )
}
