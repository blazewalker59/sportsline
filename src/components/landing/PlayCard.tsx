/**
 * A key play as the hero stands it on the floor: the Timeline's own
 * bubble on the front (a Scoring Play ink-inverted with its light, a
 * Notable one in its Team's wash), and on the back what it did: the win
 * chance it swung and the Stakes it moved. Both faces are in the DOM, so
 * a screen reader hears the whole play; the card is a toggle that turns
 * it over.
 */

import { actor, scoreLine } from './plays'
import type { DemoPlay, DemoTeam } from './plays'
import { LEAGUE_LABELS } from '@/lib/model/leagues'
import { Meter } from '@/components/signal/Meter'
import { cn } from '@/lib/utils'

function Chip({ team }: { team: DemoTeam }) {
  return (
    <span
      aria-hidden="true"
      className="inline-block size-2.5 shrink-0 rounded-[2px]"
      style={{ background: team.color }}
    />
  )
}

function Score({
  play,
  score,
  className,
}: {
  play: DemoPlay
  score: readonly [number, number]
  className?: string
}) {
  const scorer = play.side === 'away' ? 0 : 1
  const changed = play.before[scorer] !== play.after[scorer]
  return (
    <span className={cn('flex items-center gap-1.5', className)}>
      <Chip team={play.away} />
      {play.away.abbr}{' '}
      <span className={cn(scorer === 0 && changed && 'hs-tick')}>
        {score[0]}
      </span>
      –
      <span className={cn(scorer === 1 && changed && 'hs-tick')}>
        {score[1]}
      </span>{' '}
      {play.home.abbr}
      <Chip team={play.home} />
    </span>
  )
}

function Front({ play }: { play: DemoPlay }) {
  const scoring = play.kind === 'scoring'
  const big = play.tier === 3
  return (
    <span
      className={cn(
        'hs-face hs-front flex flex-col gap-1.5 px-4 pt-3 pb-3 lg:gap-2.5 lg:px-5 lg:py-4',
        scoring
          ? 'bg-foreground text-background'
          : 'team-tint border border-bubble-border text-foreground',
        big && 'hs-big',
      )}
      style={
        scoring
          ? undefined
          : ({
              '--tint-light': `color-mix(in srgb, ${actor(play).color} 50%, var(--bubble))`,
              '--tint-dark': `color-mix(in srgb, ${actor(play).color} 20%, var(--bubble))`,
            } as React.CSSProperties)
      }
    >
      <span className="flex items-center gap-2 text-3xs font-bold whitespace-nowrap uppercase">
        <span aria-hidden="true" className={cn('led', !scoring && 'led-ink')} />
        <span className="min-w-0 truncate opacity-70">
          {LEAGUE_LABELS[play.league]} · {play.segment}
        </span>
        {big && (
          <span className="ml-auto shrink-0 rounded-full bg-signal px-1.5 leading-4 text-[#121212]">
            Big play
          </span>
        )}
      </span>
      <span
        className={cn(
          'leading-none font-extrabold tracking-tight',
          big ? 'text-[20px] lg:text-[30px]' : 'text-[18px] lg:text-[26px]',
          !scoring && 'text-notable',
        )}
      >
        {play.label}
      </span>
      <span className="line-clamp-2 text-[13.5px] leading-snug font-medium lg:text-[15px]">
        {play.text}
      </span>
      <span className="mt-auto flex items-center border-t border-current/15 pt-1.5 font-label text-xs font-bold tabular-nums lg:text-sm">
        <span className="sr-only">Score after the play: </span>
        <Score play={play} score={play.before} className="hs-score-old" />
        <Score play={play} score={play.after} className="hs-score-new" />
      </span>
    </span>
  )
}

function Back({ play }: { play: DemoPlay }) {
  const [from, to] = play.win
  const swing = to - from
  const team = actor(play)
  return (
    <span className="hs-face hs-back flex flex-col gap-2 border border-border bg-surface px-4 pt-3 pb-3 text-foreground">
      <span className="flex items-center gap-2 text-3xs font-bold text-muted uppercase">
        <Chip team={team} />
        {team.name} · {play.label}
      </span>
      <span className="flex items-baseline justify-between gap-2">
        <span className="text-3xs whitespace-nowrap text-muted uppercase">
          Win chance
        </span>
        <span className="font-sans text-[22px] leading-none font-extrabold tracking-tight tabular-nums">
          {from}
          <span className="num-unit">%</span>
          <span className="mx-1 text-muted">→</span>
          {to}
          <span className="num-unit">%</span>
        </span>
      </span>
      <Meter value={to / 100} label={`${team.name} win chance`} thin />
      <span className="text-3xs font-bold text-live uppercase tabular-nums">
        {swing >= 0 ? '+' : '−'}
        {Math.abs(swing)} pts swing
      </span>
      <span className="mt-auto flex items-center gap-1.5 text-[12.5px] leading-snug">
        {play.stake ? (
          <>
            <span
              aria-hidden="true"
              className="size-1.5 rounded-full bg-signal"
            />
            <span className="font-semibold">
              {play.stake.kind === 'prediction' ? 'Prediction' : 'Fantasy'}
            </span>
            <span className="truncate text-muted">{play.stake.text}</span>
          </>
        ) : (
          <span className="text-muted">
            {scoreLine(play, play.after)} · {play.segment}
          </span>
        )}
      </span>
    </span>
  )
}

/** Both faces of a play, for an `.hs-card` button. */
export function PlayFaces({ play }: { play: DemoPlay }) {
  return (
    <>
      <Front play={play} />
      <Back play={play} />
    </>
  )
}
