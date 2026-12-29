/**
 * The board's narrowing cards under Predictions and Fantasy (LiveBoard),
 * after the native app's (native/src/ui/narrowing.rs). Each says what it
 * is in full:
 *
 * - A Matchup: its league (marked as a league: the sport's mark, the
 *   provider and period), both teams with their avatars (the Viewer's
 *   marked YOU, with records), the live score with the leader in ink, the
 *   meter (points against the projection) or the categories won one cell
 *   each, the Viewer's Starters in play and to go, and a light while any
 *   are in play.
 * - A Prediction: its title (two lines), or a Combo's Legs with their hit
 *   marks; its Odds and how far they've moved since entry; what it's worth,
 *   the gain and what it pays; a stat's progress; its Games' state.
 *
 * On a phone the cards sit in a rail and drop what's secondary (records,
 * projections, a Combo's later Legs, the payout), via `max-md:` classes
 * so the server render is right at every width.
 */

import { useNow } from './format'
import { gameStatusLabel } from './gameStatus'
import { LABEL, LED_LIVE } from './signalClasses'
import type { ScopePage } from './scopePages'
import type { FantasyLeagueView } from '@/lib/fantasy/server'
import type { MatchupSide, MatchupView } from '@/lib/fantasy/matchup'
import type { LegView, PredictionView } from '@/lib/kalshi/predictionViews'
import type { ChangeDisplay } from '@/lib/kalshi/server'
import type { GameSummary } from '@/lib/model/timeline'
import { LeagueLogo } from '@/components/brand/LeagueLogo'
import { TeamLogo } from '@/components/brand/TeamMark'
import { PlayerAvatar } from '@/components/brand/PlayerAvatar'
import { CHART_COLORS } from '@/components/charts/ChartCard'
import { periodLabel, startersInPlay } from '@/components/fantasy/MatchupHero'
import { scoreText } from '@/components/fantasy/format'
import {
  legGlyph,
  legWords,
  money,
  mostOf,
  movement,
  pct,
  priceAge,
  profitOf,
  profitText,
  toneOf,
} from '@/components/predictions/PredictionParts'
import { Meter } from '@/components/signal/Meter'
import { Num } from '@/components/signal/Num'
import { SPORTS } from '@/lib/fantasy/sports'
import { tally } from '@/lib/fantasy/categories'
import { progressShare } from '@/lib/kalshi/props'
import { isLiveGame } from '@/lib/timeline/stakes'
import { useTimeZone } from '@/lib/time/useTimeZone'
import { cn } from '@/lib/utils'

type Tiled = Exclude<ScopePage, { kind: 'all' }>

// ─── Matchups ───────────────────────────────────────────────────────────────

/** "2 in play · 3 to go", or nothing. */
export function inPlayText({
  live,
  toGo,
}: {
  live: number
  toGo: number
}): string {
  return [live > 0 && `${live} in play`, toGo > 0 && `${toGo} to go`]
    .filter(Boolean)
    .join(' · ')
}

const providerName = (l: FantasyLeagueView) =>
  l.provider === 'sleeper' ? 'Sleeper' : 'ESPN'

/** The league as the card names it: the Matchup's own name, else the league's. */
const leagueNameOf = (l: FantasyLeagueView) =>
  l.matchup?.leagueName.trim() || l.name

/** Who leads: the Viewer, their opponent, or neither (tied, a bye). */
function leaderOf(m: MatchupView): 'mine' | 'opponent' | null {
  const o = m.opponent
  if (!o || o.score === m.mine.score) return null
  return m.mine.score > o.score ? 'mine' : 'opponent'
}

/** What a screen reader hears for a Matchup card. */
export function matchupCardLabel(
  l: FantasyLeagueView,
  inPlay: { live: number; toGo: number },
): string {
  const m = l.matchup!
  let t = `${leagueNameOf(l)} league (${providerName(l)}). `
  const o = m.opponent
  if (o) {
    const lead = leaderOf(m)
    t += `Your team ${m.mine.name.trim()} ${scoreText(m, m.mine.score)}, ${o.name.trim()} ${scoreText(m, o.score)}: ${
      lead === 'mine' ? 'leading' : lead === 'opponent' ? 'trailing' : 'tied'
    }`
  } else t += `Your team ${m.mine.name.trim()}: bye week`
  const ip = inPlayText(inPlay)
  return ip ? `${t}. ${ip}` : t
}

export function MatchupCardBody({
  league: l,
  games,
}: {
  league: FantasyLeagueView
  /** The day's Games, for the Starters in play and to go. */
  games: ReadonlyArray<GameSummary>
}) {
  const timeZone = useTimeZone()
  const m = l.matchup!
  const inPlay = startersInPlay(m, games, timeZone)
  const lead = leaderOf(m)
  const theirs = m.opponent
  const name = leagueNameOf(l)
  return (
    <>
      <span data-card-league="" className="flex min-w-0 items-center gap-2">
        <LeagueLogo league={SPORTS[m.sport].league} size={18} />
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span
            title={name}
            className="line-clamp-2 font-label text-3xs leading-tight font-bold text-foreground/85 uppercase"
          >
            {name}
          </span>
          <span className={cn('flex min-w-0 items-center gap-1.5', LABEL)}>
            {inPlay.live > 0 && (
              <span
                role="img"
                aria-label="Starters in play"
                className={LED_LIVE}
              />
            )}
            <span className="truncate">
              {providerName(l)} league · {periodLabel(m)}
            </span>
          </span>
        </span>
      </span>
      <span aria-hidden="true" className="h-px w-full bg-border" />
      <MatchupRow m={m} side={m.mine} mine leads={lead !== 'opponent'} />
      {theirs ? (
        <>
          <MatchupRow m={m} side={theirs} leads={lead !== 'mine'} />
          <MatchupMeter m={m} inPlay={inPlay} />
        </>
      ) : (
        <span className={LABEL}>Bye week</span>
      )}
    </>
  )
}

function MatchupRow({
  m,
  side: s,
  mine = false,
  leads,
}: {
  m: MatchupView
  side: MatchupSide
  mine?: boolean
  /** Ahead or level: in ink; behind, muted. */
  leads: boolean
}) {
  const meta = [mine && 'You', s.record].filter(Boolean).join(' · ')
  return (
    <span
      data-side={mine ? 'mine' : 'opponent'}
      data-leads={leads ? '' : undefined}
      className="flex min-w-0 items-center gap-2"
    >
      <PlayerAvatar
        name={s.name}
        headshotUrl={s.logo}
        size={28}
        className="max-md:hidden"
      />
      <span className="flex min-w-0 flex-1 flex-col">
        <span
          title={s.name.trim()}
          className={cn(
            'line-clamp-2 text-sm leading-tight font-semibold max-md:line-clamp-1',
            !leads && 'text-muted',
          )}
        >
          {s.name.trim()}
        </span>
        {meta && <span className={cn('truncate', LABEL)}>{meta}</span>}
      </span>
      <Num className={cn('text-[26px]', !leads && 'text-muted')}>
        {scoreText(m, s.score)}
      </Num>
    </span>
  )
}

/** Categories one cell each, or the Viewer's points against their projection. */
function MatchupMeter({
  m,
  inPlay,
}: {
  m: MatchupView
  inPlay: { live: number; toGo: number }
}) {
  const o = m.opponent!
  const cats = m.categories
  let left: string
  let right: string
  let meter: React.ReactNode
  if (cats && cats.length > 0) {
    const t = tally(cats)
    const record = `${t.wins}–${t.losses}${t.ties ? `–${t.ties}` : ''}`
    meter = (
      <span
        role="img"
        aria-label={`${record} categories`}
        data-category-cells=""
        className="grid gap-[3px]"
        style={{
          gridTemplateColumns: `repeat(${cats.length}, minmax(0, 1fr))`,
        }}
      >
        {cats.map((c) => (
          <span
            key={c.statId}
            title={`${c.label}: ${c.mine}–${c.opponent}`}
            data-leader={c.leader ?? 'none'}
            className={cn(
              'h-1.5 rounded-[2px]',
              c.leader === 'mine'
                ? 'bg-foreground'
                : c.leader === 'tie'
                  ? 'bg-muted/50'
                  : c.leader === null && 'meter-seg',
            )}
            style={
              c.leader === 'opponent'
                ? { background: CHART_COLORS.opponent }
                : undefined
            }
          />
        ))}
      </span>
    )
    left = `${record} categories`
    right = inPlayText(inPlay)
  } else {
    const p = m.mine.projected
    const total = m.mine.score + o.score
    const value =
      p !== null && p > 0
        ? m.mine.score / p
        : total > 0
          ? m.mine.score / total
          : 0.5
    meter = (
      <Meter
        value={value}
        segments={20}
        thin
        label={
          p !== null && p > 0
            ? 'Your points against the projection'
            : 'Your share of the points'
        }
      />
    )
    left = inPlayText(inPlay)
    right =
      p !== null
        ? o.projected !== null
          ? `Proj ${scoreText(m, p)}–${scoreText(m, o.projected)}`
          : `Proj ${scoreText(m, p)}`
        : ''
  }
  return (
    <>
      {meter}
      {(left || right) && (
        <span
          data-card-meta=""
          className={cn('flex min-w-0 justify-between gap-2', LABEL)}
        >
          <span className="truncate">{left}</span>
          {right && (
            <span
              className={cn(
                'truncate',
                // On a phone the projection makes way; categories don't.
                !cats?.length && 'max-md:hidden',
              )}
            >
              {right}
            </span>
          )}
        </span>
      )}
    </>
  )
}

// ─── Predictions ────────────────────────────────────────────────────────────

const titleOf = (p: PredictionView) =>
  `${p.side === 'no' ? 'Not: ' : ''}${p.title}`

/** Its Legs' Games, once each, in Leg order. */
function legGames(p: PredictionView): Array<GameSummary> {
  const out: Array<GameSummary> = []
  for (const l of p.legs)
    if (l.game && !out.some((g) => g.id === l.game!.id)) out.push(l.game)
  return out
}

/**
 * Its Games' state in a few words: one Game's "CIN @ CLE · Q3 4:12", or
 * "2 live · 3 to go", "3 to go · next 1:00 PM", "4 final".
 */
export function predictionGamesText(
  p: PredictionView,
  timeZone: string | null,
): string {
  const games = legGames(p)
  if (games.length === 0) return ''
  if (games.length === 1) {
    const g = games[0]
    return `${g.awayTeam.abbreviation} @ ${g.homeTeam.abbreviation} · ${gameStatusLabel(g, timeZone)}`
  }
  const live = games.filter(isLiveGame).length
  const upcoming = games
    .filter((g) => !isLiveGame(g) && g.status !== 'final')
    .sort((a, b) => Date.parse(a.startsAt) - Date.parse(b.startsAt))
  const final = games.filter((g) => g.status === 'final').length
  const parts: Array<string> = []
  if (live > 0) parts.push(`${live} live`)
  if (upcoming.length > 0) {
    parts.push(`${upcoming.length} to go`)
    if (live === 0) parts.push(`next ${gameStatusLabel(upcoming[0], timeZone)}`)
  }
  if (final > 0 && parts.length < 2) parts.push(`${final} final`)
  return parts.join(' · ')
}

/** "180/225 pass yds" from a Leg's progress. */
function progressText(l: LegView): string | null {
  const pr = l.progress
  if (!pr) return null
  return `${pr.current}/${pr.target} ${pr.label.toLowerCase()}`
}

/** What a screen reader hears for a Prediction card. */
export function predictionCardLabel(
  p: PredictionView,
  timeZone: string | null,
): string {
  const hit = p.legs.filter((l) => l.status === 'won').length
  let t =
    p.kind === 'combo'
      ? `${p.legs.length}-leg combo, ${hit} of ${p.legs.length} hit: ${p.legs.map((l) => l.title).join(', ')}`
      : titleOf(p)
  if (p.chance !== null) {
    t += `. ${pct(p.chance)} chance`
    if (p.entryChance !== null) t += `, from ${pct(p.entryChance)} at entry`
  }
  if (p.value !== null)
    t += `. Worth ${money(p.value)} now, of a possible ${money(mostOf(p))}`
  const pr = p.legs.map(progressText).find(Boolean)
  if (pr) t += `. ${pr}`
  const games = predictionGamesText(p, timeZone)
  return games ? `${t}. ${games}` : t
}

/** Legs a Combo's card lists before "+N more" (fewer on a phone). */
const LEGS_SHOWN = 5
const LEGS_SHOWN_PHONE = 3

/** The team a Leg backs or its Player plays for, in its Game. */
function legTeam(l: LegView) {
  if (!l.game || !l.teamId) return null
  return [l.game.awayTeam, l.game.homeTeam].find((t) => t.id === l.teamId)
}

export function PredictionCardBody({
  prediction: p,
  display,
}: {
  prediction: PredictionView
  display: ChangeDisplay
}) {
  const timeZone = useTimeZone()
  const games = legGames(p)
  const live = games.some(isLiveGame)
  const combo = p.kind === 'combo'
  const hit = p.legs.filter((l) => l.status === 'won').length
  const gamesText = predictionGamesText(p, timeZone)
  const profit = profitOf(p)
  const moved = movement(p)
  const age = priceAge(p, useNow())
  const first = games.at(0)
  const stat = !combo ? p.legs.at(0)?.progress : null
  return (
    <>
      <span className="flex min-w-0 items-center gap-1.5">
        <span
          aria-hidden="true"
          className={cn('shrink-0', live ? LED_LIVE : 'led led-off')}
        />
        {!combo && first && (
          <span className="flex shrink-0 items-center gap-1">
            <LeagueLogo league={first.league} size={14} />
            <TeamLogo team={first.awayTeam} size={16} />
            <TeamLogo team={first.homeTeam} size={16} />
          </span>
        )}
        {combo && (
          <span className={cn('shrink-0', LABEL)}>
            {p.legs.length} legs · {hit} hit
          </span>
        )}
        <span
          data-card-games=""
          title={gamesText}
          className={cn(
            'min-w-0 flex-1 truncate text-right font-label text-3xs uppercase',
            live ? 'text-live' : 'text-muted',
          )}
        >
          {gamesText}
        </span>
      </span>
      {combo ? (
        <ul data-card-legs="" className="flex min-w-0 flex-col gap-1">
          {p.legs.slice(0, LEGS_SHOWN).map((l, i) => (
            <ComboLeg
              key={i}
              leg={l}
              className={i >= LEGS_SHOWN_PHONE ? 'max-md:hidden' : undefined}
            />
          ))}
          {p.legs.length > LEGS_SHOWN_PHONE && (
            <li className={cn('pl-4 md:hidden', LABEL)}>
              +{p.legs.length - LEGS_SHOWN_PHONE} more legs
            </li>
          )}
          {p.legs.length > LEGS_SHOWN && (
            <li className={cn('hidden pl-4 md:block', LABEL)}>
              +{p.legs.length - LEGS_SHOWN} more legs
            </li>
          )}
        </ul>
      ) : (
        <span
          data-card-title=""
          title={titleOf(p)}
          className="line-clamp-2 text-sm leading-tight font-semibold"
        >
          {titleOf(p)}
        </span>
      )}
      <span className="mt-auto flex min-w-0 items-end gap-2">
        {p.chance === null ? (
          <Num className="text-[28px]">—</Num>
        ) : (
          <Num className="text-[28px]" unit="%" title={pct(p.chance)}>
            {Math.round(p.chance * 100)}
          </Num>
        )}
        {moved !== null && p.entryChance !== null && (
          <span data-card-move="" className="flex flex-col pb-1">
            <span
              className={cn(
                'text-xs leading-none font-bold',
                toneOf(moved / 100),
              )}
            >
              {moved > 0 ? '▲' : moved < 0 ? '▼' : '·'} {Math.abs(moved)}
            </span>
            <span className={LABEL}>{age ?? `from ${pct(p.entryChance)}`}</span>
          </span>
        )}
        <span
          data-card-money=""
          className="ml-auto flex shrink-0 flex-col items-end pb-0.5 text-right"
        >
          {p.value !== null && (
            <span className="text-xs leading-tight font-bold">
              {money(p.value)}{' '}
              <span className="block font-normal text-muted">
                of {money(mostOf(p))}
              </span>
            </span>
          )}
          {profit && (
            <span
              className={cn(
                'text-xs leading-tight font-semibold',
                toneOf(profit.dollars),
              )}
            >
              {profitText(profit, display)}
            </span>
          )}
          {p.value === null && (
            <span className={LABEL}>Pays {money(mostOf(p))}</span>
          )}
        </span>
      </span>
      {p.chance !== null && (
        <Meter value={p.chance} segments={20} thin label="Odds" />
      )}
      {stat && (
        <span data-card-progress="" className="flex min-w-0 items-center gap-2">
          <span className="shrink-0 text-xs font-bold tabular-nums">
            {stat.current} / {stat.target} {stat.label.toLowerCase()}
          </span>
          <Meter
            value={progressShare(stat)}
            segments={12}
            thin
            label={`${stat.current} of ${stat.target} ${stat.label}`}
            className="min-w-0 flex-1"
          />
        </span>
      )}
    </>
  )
}

/** One of a Combo's Legs, compactly: its mark, team, title, chance or result. */
function ComboLeg({ leg: l, className }: { leg: LegView; className?: string }) {
  const team = legTeam(l)
  const right =
    l.status === 'won'
      ? 'Hit'
      : l.status === 'lost'
        ? 'Miss'
        : l.settled
          ? `Settled${l.chance === null ? '' : ` ${pct(l.chance)}`}`
          : l.chance !== null
            ? pct(l.chance)
            : ''
  const pr = l.progress
  return (
    <li
      data-leg=""
      data-status={l.status}
      className={cn('flex min-w-0 items-start gap-1.5', className)}
    >
      <span
        aria-label={legWords(l)}
        role="img"
        className={cn(
          'w-2.5 shrink-0 text-center text-xs leading-tight',
          l.status === 'won'
            ? 'text-positive'
            : l.status === 'lost'
              ? 'text-muted'
              : 'text-foreground',
        )}
      >
        {legGlyph(l)}
      </span>
      {team ? (
        <TeamLogo team={team} size={14} />
      ) : (
        <span aria-hidden="true" className="size-3.5 shrink-0" />
      )}
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span
          title={l.title}
          className={cn(
            'line-clamp-2 text-xs leading-tight font-semibold max-md:line-clamp-1',
            l.status === 'lost' && 'text-muted line-through',
          )}
        >
          {l.title}
        </span>
        {pr && (
          <span className="flex min-w-0 items-center gap-2 max-md:hidden">
            <span className={cn('shrink-0', LABEL)}>{progressText(l)}</span>
            <Meter
              value={progressShare(pr)}
              segments={10}
              thin
              label={`${pr.current} of ${pr.target} ${pr.label}`}
              className="max-w-24 min-w-0 flex-1"
            />
          </span>
        )}
      </span>
      <span className={cn('shrink-0', LABEL)}>{right}</span>
    </li>
  )
}

// ─── The bar over the feed ──────────────────────────────────────────────────

/**
 * What the narrowed bar says, short enough to read whole: a Game's score
 * and state, a Prediction's title (or first Leg), progress, odds and
 * worth, a Matchup's score and league.
 */
export function narrowingSummary(page: Tiled, timeZone: string | null): string {
  switch (page.kind) {
    case 'game': {
      const g = page.game
      const started = isLiveGame(g) || g.status === 'final'
      return [
        `${g.awayTeam.abbreviation} @ ${g.homeTeam.abbreviation}`,
        started && `${g.score.away}–${g.score.home}`,
        gameStatusLabel(g, timeZone),
      ]
        .filter(Boolean)
        .join(' · ')
    }
    case 'prediction': {
      const p = page.prediction
      const parts: Array<string> = []
      if (p.kind === 'combo') {
        const hit = p.legs.filter((l) => l.status === 'won').length
        const first = p.legs.at(0)
        if (first)
          parts.push(
            p.legs.length > 1
              ? `${first.title} + ${p.legs.length - 1} more`
              : first.title,
          )
        parts.push(`${hit}/${p.legs.length} legs hit`)
      } else {
        parts.push(titleOf(p))
        const pr = p.legs.map(progressText).find(Boolean)
        if (pr) parts.push(pr)
      }
      if (p.chance !== null) parts.push(pct(p.chance))
      if (p.value !== null) parts.push(`worth ${money(p.value)}`)
      return parts.join(' · ')
    }
    case 'matchup': {
      const l = page.league
      const m = l.matchup!
      const o = m.opponent
      return o
        ? `${m.mine.name.trim()} ${scoreText(m, m.mine.score)} – ${scoreText(m, o.score)} ${o.name.trim()} · ${leagueNameOf(l)}`
        : `${m.mine.name.trim()} · bye week · ${leagueNameOf(l)}`
    }
  }
}
