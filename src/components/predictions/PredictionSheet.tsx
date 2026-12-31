/**
 * A Prediction in full (CONTEXT.md): its Odds, money, and every Leg. A
 * sheet, or beside the wide Timeline its pane (same content, another frame).
 */

import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { useId, useState } from 'react'
import {
  PropProgress,
  isLivePrediction,
  legGlyph,
  legPending,
  legWords,
  money,
  mostOf,
  movement,
  pct,
  priceAge,
  profitOf,
  profitText,
  toneOf,
} from './PredictionParts'
import { PredictionGames } from './PredictionGames'
import { KalshiActions, kalshiLinksQuery } from './CashOut'
import { legFolds, legKeys } from './legFold'
import type { LegView, PredictionView } from '@/lib/kalshi/predictionViews'
import type { SheetFrame } from '@/components/chat/Sheet'
import { useNow } from '@/components/timeline/format'
import { OddsChart } from '@/components/charts/lazy'
import { LeagueLogo } from '@/components/brand/LeagueLogo'
import { TeamLogo } from '@/components/brand/TeamMark'
import { Sheet } from '@/components/chat/Sheet'
import { TeamPip } from '@/components/brand/TeamPip'
import { isPair } from '@/lib/brand/subject'
import { legTeam, predictionSubject } from '@/lib/kalshi/legTeam'
import { gameSearch } from '@/lib/timeline/gameLink'
import { PlayerButton } from '@/components/players/playerSheet'
import { Meter } from '@/components/signal/Meter'
import { Num } from '@/components/signal/Num'
import { SectionLabel } from '@/components/signal/Section'
import { isLiveGame } from '@/lib/timeline/stakes'
import { cn } from '@/lib/utils'
import { weekdayTime } from '@/lib/time/format'
import { useTimeZone } from '@/lib/time/useTimeZone'

/** A fact's value under its label: back in the reading face. */
const DD =
  'mt-0.5 font-sans text-base font-semibold tracking-normal text-foreground normal-case tabular-nums'

interface LegProps {
  leg: LegView
  /** Its place in a Combo (1-based), or null for a single's market. */
  index: number | null
  /** Its own team's pip (when the sheet isn't one team's). */
  pip: boolean
  predictionId: string
  onNavigate: () => void
}

/**
 * A combo's won Leg: only its green bar, until it's opened to all of it
 * under the bar, which stays where it was.
 */
function WonLegRow({
  open,
  onToggle,
  ...props
}: LegProps & { open: boolean; onToggle: () => void }) {
  const { leg, pip } = props
  const details = useId()
  return (
    <li className="overflow-hidden rounded-card bg-surface">
      <button
        type="button"
        onClick={onToggle}
        aria-expanded={open}
        aria-controls={open ? details : undefined}
        className="flex min-h-11 w-full items-center gap-2 border-b-2 border-positive bg-positive/15 px-4 py-2.5 text-left focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-foreground"
      >
        {pip && <TeamPip colors={legTeam(leg)?.colors} className="h-3.5 w-1" />}
        <span className="min-w-0 flex-1 text-[15px] leading-snug font-semibold">
          {leg.side === 'no' && <span className="text-muted">Not: </span>}
          {leg.title}
        </span>{' '}
        <span className="shrink-0 text-sm font-semibold">
          <span aria-hidden="true">✓ </span>Won
        </span>
        <span
          aria-hidden="true"
          className={cn(
            'text-muted transition-transform motion-reduce:transition-none',
            open && 'rotate-90',
          )}
        >
          ›
        </span>
      </button>
      {open && (
        <div id={details} className="flex flex-col gap-2.5 p-4">
          <LegDetails {...props} titled={false} />
        </div>
      )}
    </li>
  )
}

function LegRow(props: LegProps) {
  return (
    <li className="flex flex-col gap-2.5 rounded-card bg-surface p-4">
      <LegDetails {...props} titled />
    </li>
  )
}

function LegDetails({
  leg,
  index,
  pip,
  predictionId,
  onNavigate,
  titled,
}: LegProps & {
  /** Without it, what's over it says its title: only its Player is named. */
  titled: boolean
}) {
  const links = useQuery({
    ...kalshiLinksQuery(predictionId),
    enabled: index !== null,
  })
  const kalshi = leg.eventTicker ? links.data?.legs[leg.eventTicker] : undefined
  const g = leg.game
  const timeZone = useTimeZone()
  const live = g !== null && isLiveGame(g)
  return (
    <>
      <span className="flex items-center justify-between gap-2 text-3xs text-muted uppercase">
        <span className="flex min-w-0 items-center gap-1.5 truncate">
          {live && <span className="led led-pulse" aria-hidden="true" />}
          {index !== null && `Leg ${index}`}
          {leg.settled ? (
            <span>
              {index !== null && '· '}Settled in between
              {leg.chance !== null && ` at ${pct(leg.chance)}`}
            </span>
          ) : (
            leg.status === 'pending' &&
            leg.chance !== null && (
              <span>
                {index !== null && '· '}Odds {pct(leg.chance)}
              </span>
            )
          )}
        </span>
        <span className="flex shrink-0 items-center gap-2">
          {kalshi && (
            <a
              href={kalshi}
              target="_blank"
              rel="noopener noreferrer"
              aria-label={`Leg ${index} on Kalshi`}
              className="underline-offset-2 hover:text-foreground hover:underline"
            >
              Kalshi ↗
            </a>
          )}
          <span
            aria-label={legWords(leg)}
            className={cn(
              'text-xs',
              leg.status === 'lost' ? 'text-muted' : 'text-foreground',
            )}
          >
            {legGlyph(leg)}
          </span>
        </span>
      </span>
      {!titled && leg.playerId && (
        <PlayerButton
          playerId={leg.playerId}
          className="self-start text-sm font-semibold underline-offset-2 hover:underline"
        >
          {leg.playerName ?? 'Player'}
        </PlayerButton>
      )}
      {titled && (
        <span className="flex items-start gap-2">
          {pip && (
            <TeamPip colors={legTeam(leg)?.colors} className="mt-1 h-3.5 w-1" />
          )}
          <span
            className={cn(
              'min-w-0 flex-1 text-[15px] leading-snug font-semibold',
              leg.status === 'lost' && 'text-muted line-through',
            )}
          >
            {leg.side === 'no' && <span className="text-muted">Not: </span>}
            {leg.playerId ? (
              <PlayerButton
                playerId={leg.playerId}
                className="underline-offset-2 hover:underline"
              >
                {leg.title}
              </PlayerButton>
            ) : (
              leg.title
            )}
          </span>
        </span>
      )}
      {leg.progress ? (
        <PropProgress progress={leg.progress} side={leg.side} />
      ) : (
        legPending(leg) &&
        leg.chance !== null && (
          <Meter
            value={leg.chance}
            segments={20}
            thin
            label={`Odds ${pct(leg.chance)}`}
          />
        )
      )}
      {g && (
        <Link
          to="/"
          search={gameSearch(g.id, g.sportsDay)}
          onClick={onNavigate}
          className="well flex items-center gap-1.5 self-start rounded-control px-2 py-1 text-xs text-muted hover:text-foreground"
        >
          <LeagueLogo league={g.league} size={12} />
          <TeamLogo team={g.awayTeam} size={14} />
          <span className="tabular-nums">
            {g.awayTeam.abbreviation}
            {g.status !== 'scheduled' && ` ${g.score.away}`} –{' '}
            {g.status !== 'scheduled' && `${g.score.home} `}
            {g.homeTeam.abbreviation}
          </span>
          <TeamLogo team={g.homeTeam} size={14} />
          <span className={cn(live && 'font-semibold text-live')}>
            ·{' '}
            {live
              ? (g.situation?.segmentLabel ?? 'Live')
              : g.status === 'final'
                ? 'Final'
                : weekdayTime(g.startsAt, timeZone)}
          </span>
        </Link>
      )}
    </>
  )
}

/** A Prediction in full, as a bottom sheet (PredictionDetail). */
export function PredictionSheet({
  prediction,
  onClose,
  onNavigate = onClose,
}: {
  prediction: PredictionView
  onClose: () => void
  /** A link inside it was followed (by default, it closes). */
  onNavigate?: () => void
}) {
  return (
    <PredictionDetail
      prediction={prediction}
      onNavigate={onNavigate}
      frame={(parts) => <Sheet {...parts} onClose={onClose} />}
    />
  )
}

/**
 * A Prediction in full: Odds, money, and every Leg with its Game. It
 * wears its team's color (the Player's, the team picked, or a combo's on
 * one team), or both teams' when it's on one Game (a total, a same-game
 * combo); otherwise each Leg shows its own team. `frame` lays it out: a
 * Sheet, or the wide Timeline's pane.
 */
export function PredictionDetail({
  prediction: p,
  onNavigate,
  frame,
}: {
  prediction: PredictionView
  /** A link inside it was followed (a sheet closes; a pane is replaced). */
  onNavigate: () => void
  frame: SheetFrame
}) {
  const move = movement(p)
  const age = priceAge(p, useNow())
  const settled = p.status !== 'open'
  const combo = p.kind === 'combo'
  const subject = predictionSubject(p.legs)
  // Each Leg's own team, unless the whole sheet is one team's.
  const pips = !subject || isPair(subject)
  const live = isLivePrediction(p)
  // The won Legs opened again, by key: each on its own, through a refresh.
  const [opened, setOpened] = useState<ReadonlySet<string>>(new Set())
  const toggle = (key: string) =>
    setOpened((was) => {
      const now = new Set(was)
      if (!now.delete(key)) now.add(key)
      return now
    })
  const keys = legKeys(p)
  return frame({
    title: combo ? 'Combo' : 'Prediction',
    subject,
    children: (
      <>
        <header className="flex flex-col gap-2 rounded-card bg-surface p-4">
          <span className="flex items-center gap-2 text-3xs text-muted uppercase">
            {live && <span className="led led-pulse" aria-hidden="true" />}
            {combo ? `${p.legs.length} legs · ` : ''}
            {money(p.cost)} to win {money(mostOf(p))}
          </span>
          <h2 className="text-lg leading-snug font-bold">
            {p.side === 'no' && <span className="text-muted">Not: </span>}
            {p.title}
          </h2>
          {settled ? (
            <span className="text-sm font-semibold">
              <span className="mr-1" aria-hidden="true">
                {p.result === 'won' ? '●' : '○'}
              </span>
              {p.status === 'closed'
                ? 'Sold'
                : p.result === 'won'
                  ? 'Won'
                  : p.result === 'lost'
                    ? 'Lost'
                    : p.payout
                      ? 'Settled'
                      : 'Voided'}
              {p.pnl !== null && (
                <span className={toneOf(p.pnl)}>
                  {` · ${p.pnl >= 0 ? '+' : ''}${money(p.pnl)}`}
                </span>
              )}
              {p.sold !== undefined && p.status !== 'closed' && (
                <span className="text-muted">
                  {` · ${Number(p.sold.toFixed(2))} sold early`}
                </span>
              )}
            </span>
          ) : (
            <span className="flex items-end justify-between gap-3">
              <Num
                unit={p.chance === null ? undefined : '%'}
                className="text-[76px]"
              >
                {p.chance === null ? '—' : Math.round(p.chance * 100)}
              </Num>
              <span className="pb-1 text-right text-3xs text-muted uppercase">
                Odds {age ?? 'now'}
                {move !== null && (
                  <span className="block tabular-nums">
                    {move > 0 ? '▲' : move < 0 ? '▼' : '·'} {Math.abs(move)} pts
                    from {pct(p.entryChance!)}
                    <span className="block">when you got in</span>
                  </span>
                )}
              </span>
            </span>
          )}
        </header>
        <dl className="grid grid-cols-3 gap-2 rounded-card bg-surface p-4 text-3xs text-muted uppercase">
          <div>
            <dt className="subject-ink">
              {settled ? 'Contracts' : 'Max payout'}
            </dt>
            <dd className={DD}>
              {!settled
                ? money(mostOf(p))
                : Number.isInteger(p.contracts)
                  ? p.contracts
                  : p.contracts.toFixed(2)}
            </dd>
          </div>
          <div>
            <dt className="subject-ink">Cost</dt>
            <dd className={DD}>{money(p.cost)}</dd>
          </div>
          <div className={cn(!settled && 'order-first')}>
            <dt className="subject-ink">
              {settled ? 'Payout' : age ? `Worth ${age}` : 'Cash out now'}
            </dt>
            <dd className={DD}>
              {settled
                ? p.payout === null
                  ? '—'
                  : money(p.payout)
                : p.value === null
                  ? '—'
                  : money(p.value)}
              {!settled &&
                (() => {
                  const profit = profitOf(p)
                  return profit ? (
                    <span
                      className={cn(
                        'block text-2xs font-semibold',
                        toneOf(profit.dollars),
                      )}
                    >
                      {profitText(profit, 'dollars')}
                      {profit.percent !== null &&
                        ` (${profitText(profit, 'percent')})`}
                    </span>
                  ) : null
                })()}
            </dd>
          </div>
        </dl>
        <KalshiActions prediction={p} />
        <OddsChart predictionId={p.id} />
        <section>
          <SectionLabel
            as="h3"
            title={combo ? `${p.legs.length} legs` : 'Market'}
          >
            {combo &&
              `${p.legs.filter((l) => !legPending(l)).length} of ${p.legs.length} settled`}
          </SectionLabel>
          <ul className="flex flex-col gap-2">
            {p.legs.map((leg, i) => {
              const key = keys[i]
              const props = {
                leg,
                index: combo ? i + 1 : null,
                pip: pips,
                predictionId: p.id,
                onNavigate,
              }
              return legFolds(p, leg) ? (
                <WonLegRow
                  key={key}
                  {...props}
                  open={opened.has(key)}
                  onToggle={() => toggle(key)}
                />
              ) : (
                <LegRow key={key} {...props} />
              )
            })}
          </ul>
        </section>
        <PredictionGames
          legs={p.legs.filter((l, i) => !legFolds(p, l) || opened.has(keys[i]))}
          onNavigate={onNavigate}
        />
      </>
    ),
  })
}
