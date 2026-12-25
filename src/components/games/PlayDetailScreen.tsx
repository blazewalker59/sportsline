import { useQuery } from '@tanstack/react-query'
import { Link, Navigate } from '@tanstack/react-router'
import type { ZonePitch } from '@/components/mlb/StrikeZone'
import type { PlayDetail } from '@/lib/games/server'
import { Sheet } from '@/components/chat/Sheet'
import { LeagueLogo } from '@/components/brand/LeagueLogo'
import { TeamMark } from '@/components/brand/TeamMark'
import { PlayText } from '@/components/chat/PlayText'
import { ReactButton, ReactionsProvider } from '@/components/chat/Reactions'
import { FollowButton } from '@/components/follows/FollowButton'
import { PlayerAvatar } from '@/components/brand/PlayerAvatar'
import { AppHeader } from '@/components/layout/AppHeader'
import { InlineError } from '@/components/layout/RouteStates'
import { CardSkeleton } from '@/components/layout/Skeleton'
import { Bases } from '@/components/mlb/Bases'
import { StrikeZone, pitchStyle } from '@/components/mlb/StrikeZone'
import { Rink } from '@/components/nhl/Rink'
import { Num } from '@/components/signal/Num'
import { SectionLabel } from '@/components/signal/Section'
import { playDetailQuery } from '@/lib/games/queries'
import { gameSearch, playSearch } from '@/lib/timeline/gameLink'
import { PlayerButton } from '@/components/players/playerSheet'
import { teamSubject } from '@/lib/brand/subject'
import { cn } from '@/lib/utils'
import { clockTime } from '@/lib/time/format'
import { useTimeZone } from '@/lib/time/useTimeZone'

interface MlbPitch extends ZonePitch {
  type: string | null
  mph: number | null
  call: string | null
  balls: number | null
  strikes: number | null
}

interface MlbDetail {
  outs?: number | null
  rbi?: number
  reviewed?: boolean
  basesBefore?: {
    first: string | null
    second: string | null
    third: string | null
  }
  basesAfter?: {
    first: string | null
    second: string | null
    third: string | null
  }
  pitches?: Array<MlbPitch>
  hit?: {
    exitVelocity: number | null
    launchAngle: number | null
    distance: number | null
    trajectory: string | null
  } | null
}

interface NflDetail {
  yards?: number | null
  before?: string | null
  after?: string | null
  drive?: {
    number: number
    description: string | null
    result: string | null
  } | null
}

function NflContext({ detail }: { detail: NflDetail }) {
  return (
    <>
      <Readouts>
        <Stat label="Before" value={detail.before ?? '–'} />
        <Stat
          label="Yards"
          value={detail.yards != null ? String(detail.yards) : '–'}
        />
        <Stat label="After" value={detail.after ?? '–'} />
      </Readouts>
      {detail.drive && (
        <p className="rounded-card border border-border bg-surface px-4 py-2.5 text-sm text-muted">
          Drive {detail.drive.number}
          {detail.drive.description && ` · ${detail.drive.description}`}
          {detail.drive.result && ` · ${detail.drive.result}`}
        </p>
      )}
    </>
  )
}

interface NhlDetail {
  shotType?: string | null
  strength?: string | null
  reason?: string | null
  x?: number | null
  y?: number | null
  penalty?: { infraction: string; minutes: number | null } | null
}

function NhlContext({
  detail,
  scoring,
}: {
  detail: NhlDetail
  scoring: boolean
}) {
  const facts = [
    detail.strength && ['Strength', detail.strength],
    detail.shotType && ['Shot', detail.shotType.replaceAll('-', ' ')],
    detail.reason && ['Result', detail.reason],
    detail.penalty && [
      'Penalty',
      `${detail.penalty.infraction}${detail.penalty.minutes ? ` · ${detail.penalty.minutes} min` : ''}`,
    ],
  ].filter(Boolean) as Array<[string, string]>
  return (
    <>
      {facts.length > 0 && (
        <Readouts className="grid-cols-2 sm:grid-cols-3">
          {facts.map(([label, value]) => (
            <Stat key={label} label={label} value={value} />
          ))}
        </Readouts>
      )}
      {detail.x != null && detail.y != null && (
        <section className="rounded-card border border-border bg-surface p-3">
          <Rink x={detail.x} y={detail.y} lit={scoring} />
        </section>
      )}
    </>
  )
}

const ROLE_LABELS: Record<string, string> = {
  steal: 'Steal',
  'sub in': 'Checked in',
  'sub out': 'Checked out',
  scorer: 'Goal',
  assist: 'Assist',
  goalie: 'Goalie',
  shooter: 'Shooter',
  blocker: 'Blocked shot',
  hitter: 'Hit',
  hittee: 'Hit by',
  winner: 'Won faceoff',
  loser: 'Lost faceoff',
  'drew penalty': 'Drew penalty',
  passer: 'Passer',
  receiver: 'Receiver',
  rusher: 'Rusher',
  tackler: 'Tackler',
  penalized: 'Penalized',
  kicker: 'Kicker',
  punter: 'Punter',
  returner: 'Returner',
  batter: 'Batter',
  pitcher: 'Pitcher',
  runner: 'Runner',
  fielder: 'Fielder',
  substitute: 'Substitute',
}

/**
 * Old Play Detail links (/plays/:id) open the Play as a sheet over the
 * Timeline, on the Play's Sports Day.
 */
export function PlayDetailScreen({ playId }: { playId: string }) {
  const { data, isPending } = useQuery(playDetailQuery(playId))
  // The route's loader redirects before this renders; it shows only when
  // there's no such Play.
  if (data)
    return (
      <Navigate
        to="/"
        search={playSearch(playId, data.item.sportsDay)}
        replace
      />
    )
  return (
    <div className="mx-auto max-w-xl px-4">
      <AppHeader />
      {!isPending && (
        <p className="mt-16 text-center text-sm text-muted">Play not found.</p>
      )}
    </div>
  )
}

/**
 * A Play's detail in a sheet over the Timeline, in the color of the team
 * whose Play it is (as its bubble in the feed).
 */
export function PlaySheet({
  playId,
  onClose,
}: {
  playId: string
  onClose: () => void
}) {
  const query = useQuery(playDetailQuery(playId))
  const { data, isPending } = query
  const item = data?.item
  const acting = item?.side
    ? item.side === 'home'
      ? item.homeTeam
      : item.awayTeam
    : null
  return (
    <Sheet title="Play" subject={teamSubject(acting?.colors)} onClose={onClose}>
      {isPending ? (
        <CardSkeleton />
      ) : query.isError && data === undefined ? (
        <InlineError
          what="this play"
          error={query.error}
          onRetry={() => query.refetch()}
          className="my-6"
        />
      ) : !data ? (
        <p className="py-10 text-center text-sm text-muted">Play not found.</p>
      ) : (
        // Its own Sports Day's Reactions: it may not be the Timeline's, and
        // a Player's page has none.
        <ReactionsProvider sportsDay={data.item.sportsDay}>
          <Play detail={data} />
        </ReactionsProvider>
      )}
    </Sheet>
  )
}

const FACT_WORDS: Record<string, string> = {
  score: 'score',
  result: 'result',
  yards: 'yards',
  players: 'player',
}

/** "Revised yards", "Revised result, player". */
function revisedLabel(facts: ReadonlyArray<string>): string {
  const words = facts.flatMap((f) => FACT_WORDS[f] ?? [])
  return ['Revised', words.join(', ')].filter(Boolean).join(' ')
}

function Play({ detail }: { detail: PlayDetail }) {
  const { item, game } = detail
  const mlb = item.league === 'mlb' ? (item.detail as MlbDetail | null) : null
  const overturn = item.kind === 'overturn'
  const timeZone = useTimeZone()
  const live = game.status === 'live' || game.status === 'delayed'
  const scoring = item.significance === 'scoring' && !overturn
  // The score this Play changed is lit while its Game is live.
  const lit = scoring && live ? item.side : null
  return (
    <article className="flex flex-col gap-4">
      <Link
        to="/"
        search={(prev) => ({
          ...prev,
          play: undefined,
          ...gameSearch(game.id, game.sportsDay),
        })}
        className="flex items-center justify-between gap-3 rounded-card border border-border bg-surface px-4 py-2.5 text-sm"
      >
        <span className="flex items-center gap-2 font-semibold">
          <LeagueLogo league={item.league} size={18} />
          <TeamMark team={game.awayTeam} />
          <span className="font-normal text-muted">@</span>
          <TeamMark team={game.homeTeam} />
        </span>
        <span className="flex items-center gap-2 text-3xs text-muted uppercase">
          {live && <span aria-hidden="true" className="led led-pulse" />}
          Game →
        </span>
      </Link>

      <header className="rounded-card border border-border bg-surface p-4">
        <div className="mb-2.5 flex flex-wrap items-center gap-2 text-3xs uppercase">
          {item.significance && !overturn && (
            <span className="flex items-center gap-2 text-muted">
              <span
                aria-hidden="true"
                className={cn(
                  'led',
                  item.significance === 'scoring'
                    ? live && 'led-pulse'
                    : item.significance === 'notable'
                      ? 'led-ink'
                      : 'led-off',
                )}
              />
              <span
                className={cn(
                  item.significance === 'scoring' && 'text-scoring',
                )}
              >
                {item.significance}
              </span>
            </span>
          )}
          {overturn && (
            <span className="rounded-[5px] bg-foreground px-1.5 text-background">
              Overturned
            </span>
          )}
          {item.status === 'overturned' && (
            <span className="rounded-[5px] bg-foreground px-1.5 text-background">
              Later overturned
            </span>
          )}
          {item.revisedFacts?.length && item.status === 'active' ? (
            <span className="rounded-[5px] border border-border px-1.5 text-muted">
              {revisedLabel(item.revisedFacts)}
            </span>
          ) : null}
          {mlb?.reviewed && (
            <span className="rounded-[5px] border border-border px-1.5 text-muted">
              Reviewed
            </span>
          )}
          <span className="ml-auto text-muted">
            {clockTime(item.occurredAt, timeZone)}
          </span>
        </div>
        <div className="flex items-start gap-3">
          <h1
            className={cn(
              'min-w-0 flex-1 text-xl leading-snug font-semibold tracking-tight',
              item.status === 'overturned' && 'line-through',
            )}
          >
            <PlayText item={item} />
          </h1>
          <ReactButton item={item} />
        </div>
        {/* The situation after the Play, as readouts in a well. */}
        <div
          className="well mt-4 grid grid-cols-3 items-end gap-2 rounded-[14px] px-3 py-3 text-center"
          aria-label={`${game.awayTeam.abbreviation} ${item.score.away}, ${game.homeTeam.abbreviation} ${item.score.home}, ${item.segmentLabel}`}
          role="group"
        >
          <Readout label={game.awayTeam.abbreviation}>
            <Num className={cn('text-4xl', lit === 'away' && 'text-scoring')}>
              {item.score.away}
            </Num>
          </Readout>
          <Readout label="When">
            <span className="block truncate pb-0.5 font-label text-sm font-bold">
              {item.segmentLabel || '–'}
            </span>
          </Readout>
          <Readout label={game.homeTeam.abbreviation}>
            <Num className={cn('text-4xl', lit === 'home' && 'text-scoring')}>
              {item.score.home}
            </Num>
          </Readout>
        </div>
      </header>

      {mlb && <MlbContext detail={mlb} />}
      {(item.league === 'nfl' || item.league === 'cfb') && item.detail && (
        <NflContext detail={item.detail as NflDetail} />
      )}
      {item.league === 'nhl' && item.detail && (
        <NhlContext
          detail={item.detail as NhlDetail}
          scoring={scoring && live}
        />
      )}

      {detail.players.length > 0 && (
        <section>
          <SectionLabel
            title={detail.players.length === 1 ? 'Involved player' : 'Players'}
          >
            {item.league === 'mlb' && 'This game'}
          </SectionLabel>
          <ul className="divide-y divide-border rounded-card border border-border bg-surface">
            {detail.players.map(({ player, lines, headshotUrl, team }) => (
              <li key={player.id} className="flex items-center gap-3 px-4 py-3">
                <PlayerButton
                  playerId={player.id}
                  className="flex min-w-0 flex-1 items-center gap-3"
                >
                  <PlayerAvatar
                    name={player.name}
                    headshotUrl={headshotUrl}
                    team={team}
                    size={44}
                  />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-semibold">
                      {player.name}
                    </span>
                    <span className="block truncate text-3xs text-muted uppercase">
                      {ROLE_LABELS[player.role] ?? player.role}
                    </span>
                    {lines.length > 0 && (
                      <span className="mt-0.5 block truncate text-xs text-foreground/80 tabular-nums">
                        {lines.join(' · ')}
                      </span>
                    )}
                  </span>
                </PlayerButton>
                <FollowButton
                  follow={{ kind: 'player', playerId: player.id }}
                />
              </li>
            ))}
          </ul>
        </section>
      )}
    </article>
  )
}

/** A readout in the situation well: its label over its value. */
function Readout({
  label,
  children,
}: {
  label: string
  children: React.ReactNode
}) {
  return (
    <div className="flex min-w-0 flex-col items-center gap-2">
      <span className="text-3xs text-muted uppercase">{label}</span>
      {children}
    </div>
  )
}

function MlbContext({ detail }: { detail: MlbDetail }) {
  const pitches = detail.pitches ?? []
  const hit = detail.hit
  return (
    <>
      {(detail.basesBefore || detail.outs != null) && (
        <section className="well flex items-center justify-around rounded-card px-4 py-3 text-3xs text-muted uppercase">
          {detail.basesBefore && (
            <BaseState label="Before" bases={detail.basesBefore} />
          )}
          {detail.basesAfter && (
            <BaseState label="After" bases={detail.basesAfter} />
          )}
          {detail.outs != null && (
            <span className="flex flex-col items-center gap-1.5">
              <Outs outs={detail.outs} />
              <span aria-hidden="true">
                {detail.outs === 1 ? 'out' : 'outs'}
              </span>
            </span>
          )}
          {detail.rbi ? (
            <span className="flex flex-col items-center gap-1">
              <span className="text-lg leading-none font-semibold text-foreground tabular-nums">
                {detail.rbi}
              </span>
              RBI
            </span>
          ) : null}
        </section>
      )}

      {hit && (hit.exitVelocity || hit.distance) && (
        <Readouts>
          <Stat
            label="Exit velo"
            value={
              hit.exitVelocity ? `${hit.exitVelocity.toFixed(1)} mph` : '–'
            }
          />
          <Stat
            label="Launch angle"
            value={hit.launchAngle != null ? `${hit.launchAngle}°` : '–'}
          />
          <Stat
            label="Distance"
            value={hit.distance ? `${hit.distance} ft` : '–'}
          />
        </Readouts>
      )}

      {pitches.length > 0 && (
        <section>
          <SectionLabel
            title={`${pitches.length} ${pitches.length === 1 ? 'pitch' : 'pitches'}`}
          />
          <div className="flex flex-col items-center gap-4 rounded-card border border-border bg-surface p-4 sm:flex-row sm:items-start">
            <StrikeZone pitches={pitches} />
            <ol className="w-full flex-1 text-sm">
              {pitches.map((p, i) => (
                <li
                  key={i}
                  className="flex items-center gap-2 border-b border-border py-1.5 last:border-0"
                >
                  <span
                    className="flex size-6 shrink-0 items-center justify-center rounded-full font-label text-3xs font-bold tabular-nums"
                    style={{
                      background: pitchStyle(p).fill,
                      color: pitchStyle(p).ink,
                      boxShadow: `inset 0 0 0 1px ${pitchStyle(p).stroke}`,
                    }}
                  >
                    {p.number ?? i + 1}
                  </span>
                  <span className="min-w-0 flex-1 truncate">
                    {p.call}
                    <span className="block text-xs text-muted">
                      {[p.type, p.mph ? `${p.mph.toFixed(1)} mph` : null]
                        .filter(Boolean)
                        .join(' · ')}
                    </span>
                  </span>
                  {p.balls != null && (
                    <span className="font-label text-xs text-muted tabular-nums">
                      {p.balls}-{p.strikes}
                    </span>
                  )}
                </li>
              ))}
            </ol>
          </div>
          <p className="mt-1.5 px-1 text-3xs text-muted uppercase">
            Catcher’s view.
          </p>
        </section>
      )}
    </>
  )
}

function BaseState({
  label,
  bases,
}: {
  label: string
  bases: { first: string | null; second: string | null; third: string | null }
}) {
  const names = [
    bases.first && `1B ${bases.first}`,
    bases.second && `2B ${bases.second}`,
    bases.third && `3B ${bases.third}`,
  ]
    .filter(Boolean)
    .join(', ')
  return (
    <span
      className="flex flex-col items-center gap-1"
      title={names || 'Bases empty'}
    >
      <Bases
        first={Boolean(bases.first)}
        second={Boolean(bases.second)}
        third={Boolean(bases.third)}
        size={30}
      />
      {label}
    </span>
  )
}

/** A row of readouts, recessed in one well. */
function Readouts({
  className,
  children,
}: {
  className?: string
  children: React.ReactNode
}) {
  return (
    <section
      className={cn(
        'well grid grid-cols-3 gap-2 rounded-card px-2 py-3 text-center',
        className,
      )}
    >
      {children}
    </section>
  )
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-1 px-1">
      <p className="text-3xs text-muted uppercase">{label}</p>
      <p className="text-base font-semibold tabular-nums">{value}</p>
    </div>
  )
}

/** Outs as three lights: ink for each out, unlit for the rest. */
function Outs({ outs }: { outs: number }) {
  return (
    <span
      role="img"
      aria-label={`${outs} ${outs === 1 ? 'out' : 'outs'}`}
      className="flex h-[30px] items-center gap-1.5"
    >
      {[0, 1, 2].map((i) => (
        <span
          key={i}
          className={cn('led size-2.5', i < outs ? 'led-ink' : 'led-off')}
        />
      ))}
    </span>
  )
}
