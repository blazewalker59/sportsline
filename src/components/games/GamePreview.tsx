/**
 * What's known before a Game starts (CONTEXT.md, "Game Preview"): when,
 * where and on what, each side's chance, how they've been playing, who
 * leads them and who's in doubt.
 */

import type { GameSummary } from '@/lib/model/timeline'
import type { GamePreview as Preview } from '@/lib/games/preview'
import type { GameKalshi } from '@/lib/kalshi/gameLines'
import { KalshiLines } from '@/components/games/KalshiLines'
import { PlayerAvatar } from '@/components/brand/PlayerAvatar'
import { TeamLogo } from '@/components/brand/TeamMark'
import { PlayerButton } from '@/components/players/playerSheet'
import { SectionLabel } from '@/components/signal/Section'
import { pairSubject, subjectStyle, teamSubject } from '@/lib/brand/subject'
import { clockTime, dateLabel } from '@/lib/time/format'
import { useTimeZone } from '@/lib/time/useTimeZone'
import { cn } from '@/lib/utils'

const AWAY = 'var(--subject-line-a, var(--color-accent))'
const HOME = 'var(--subject-line-b, var(--manager-1))'
const CARD = 'rounded-card border border-border bg-surface'

export function GamePreview({
  game,
  preview: p,
  kalshi = null,
}: {
  game: GameSummary
  preview: Preview
  /** Its prices say what the line would, so they take its place. */
  kalshi?: GameKalshi | null
}) {
  const timeZone = useTimeZone()
  const away = p.homeChance === null ? null : pct(1 - p.homeChance)
  const facts: Array<[string, string]> = []
  const priced = kalshi && (kalshi.winner || kalshi.spread || kalshi.total)
  if (p.line && !priced) facts.push(['Line', p.line])
  if (p.overUnder !== null && !priced)
    facts.push(['Over/under', String(p.overUnder)])
  const rows: Array<[string, React.ReactNode, React.ReactNode]> = []
  if (p.away.record || p.home.record)
    rows.push(['Record', p.away.record ?? '—', p.home.record ?? '—'])
  if (p.away.venueRecord || p.home.venueRecord)
    rows.push([
      'Road / home',
      p.away.venueRecord ?? '—',
      p.home.venueRecord ?? '—',
    ])
  if (p.away.form.length > 0 || p.home.form.length > 0)
    rows.push([
      'Last 5',
      <Form key="a" form={p.away.form} />,
      <Form key="h" form={p.home.form} />,
    ])
  const hurt = [
    { team: game.awayTeam, list: p.away.injuries },
    { team: game.homeTeam, list: p.home.injuries },
  ].filter((t) => t.list.length > 0)
  return (
    <section
      aria-label="Preview"
      data-game-preview=""
      className="subject mb-4 flex flex-col gap-3"
      style={subjectStyle(
        pairSubject(
          teamSubject(game.awayTeam.colors),
          teamSubject(game.homeTeam.colors),
        ),
      )}
    >
      <div className={cn(CARD, 'flex flex-col gap-1 p-4')}>
        <span className="text-lg leading-tight font-bold tabular-nums">
          {dateLabel(game.startsAt, timeZone)} ·{' '}
          {clockTime(game.startsAt, timeZone)}
        </span>
        {p.venue && <span className="text-sm text-muted">{p.venue}</span>}
        {p.channels.length > 0 && (
          <span className="text-sm text-muted">{p.channels.join(' · ')}</span>
        )}
        {facts.length > 0 && (
          <dl className="mt-3 grid grid-cols-2 gap-2 border-t border-border pt-3">
            {facts.map(([label, value]) => (
              <div key={label}>
                <dt className="text-3xs text-muted uppercase">{label}</dt>
                <dd className="text-sm font-semibold tabular-nums">{value}</dd>
              </div>
            ))}
          </dl>
        )}
      </div>

      {kalshi && <KalshiLines game={game} kalshi={kalshi} />}

      {away !== null && (
        <div className={cn(CARD, 'flex flex-col gap-2 p-4')}>
          <div className="flex items-baseline justify-between">
            <span className="text-xl font-bold tabular-nums">{away}%</span>
            <span className="text-3xs text-muted uppercase">Win chance</span>
            <span className="text-xl font-bold tabular-nums">
              {100 - away}%
            </span>
          </div>
          <div
            role="img"
            aria-label={`${game.awayTeam.abbreviation} ${away}%, ${game.homeTeam.abbreviation} ${100 - away}%`}
            className="flex h-1.5 gap-1"
          >
            <span
              className="rounded-full"
              style={{ flexGrow: away, background: AWAY }}
            />
            <span
              className="rounded-full"
              style={{ flexGrow: 100 - away, background: HOME }}
            />
          </div>
        </div>
      )}

      {(rows.length > 0 || p.series) && (
        <div className={cn(CARD, 'flex flex-col gap-3 p-4')}>
          {rows.map(([label, a, h]) => (
            <div
              key={label}
              className="grid grid-cols-[1fr_auto_1fr] items-center gap-2 text-sm font-semibold tabular-nums"
            >
              <span>{a}</span>
              <span className="text-3xs font-normal text-muted uppercase">
                {label}
              </span>
              <span className="justify-self-end">{h}</span>
            </div>
          ))}
          {p.series && (
            <span className="text-center text-xs text-muted">{p.series}</span>
          )}
        </div>
      )}

      {p.leaders.length > 0 && (
        <>
          <SectionLabel title="Leaders" />
          <div className={cn(CARD, 'divide-y divide-border')}>
            {p.leaders.map((l) => (
              <div key={l.label} className="flex flex-col gap-2 px-4 py-3">
                <span className="text-center text-3xs text-muted uppercase">
                  {l.label}
                </span>
                <div className="grid grid-cols-2 gap-3">
                  <Leader leader={l.away} />
                  <Leader leader={l.home} home />
                </div>
              </div>
            ))}
          </div>
        </>
      )}

      {hurt.length > 0 && (
        <>
          <SectionLabel title="Injuries" />
          <div className={cn(CARD, 'divide-y divide-border')}>
            {hurt.map(({ team, list }) => (
              <div key={team.id} className="flex gap-3 px-4 py-3">
                <TeamLogo team={team} size={20} />
                <ul className="flex min-w-0 flex-1 flex-col gap-1.5 text-sm">
                  {list.map((i) => (
                    <li key={i.name} className="flex justify-between gap-3">
                      <span className="min-w-0">
                        {i.name}
                        {i.position && (
                          <span className="ml-1.5 text-xs text-muted">
                            {i.position}
                          </span>
                        )}
                      </span>
                      <span className="shrink-0 text-muted">{i.status}</span>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </div>
        </>
      )}
    </section>
  )
}

/** Never 0 or 100: it hasn't been played. */
const pct = (chance: number) =>
  Math.min(99, Math.max(1, Math.round(chance * 100)))

function Form({ form }: { form: Preview['home']['form'] }) {
  if (form.length === 0) return '—'
  return (
    <span className="flex gap-1.5">
      {form.map((g, i) => (
        <span
          key={i}
          title={g.text}
          className={g.result === 'W' ? 'text-positive' : 'text-muted'}
        >
          {g.result}
        </span>
      ))}
    </span>
  )
}

function Leader({
  leader: l,
  home,
}: {
  leader: Preview['leaders'][number]['away']
  home?: boolean
}) {
  if (!l) return <span />
  const inside = (
    <>
      <PlayerAvatar name={l.name} headshotUrl={l.headshotUrl} size={32} />
      <span className={cn('flex min-w-0 flex-col', home && 'items-end')}>
        <span className="text-base leading-tight font-bold tabular-nums">
          {l.value}
        </span>
        <span className="text-xs leading-tight text-muted">{l.name}</span>
      </span>
    </>
  )
  const row = cn(
    'flex min-w-0 items-center gap-2',
    home ? 'flex-row-reverse text-right' : 'text-left',
  )
  return l.playerId ? (
    <PlayerButton playerId={l.playerId} className={row}>
      {inside}
    </PlayerButton>
  ) : (
    <span className={row}>{inside}</span>
  )
}
