import { Section } from './Section'
import type { PlayerOverview } from '@/lib/model/types'
import type { nbaGroup } from '@/lib/players/stats'
import { PlayerForm } from '@/components/charts/lazy'
import { formatDate } from '@/lib/time/format'
import { useTimeZone } from '@/lib/time/useTimeZone'
import { cn } from '@/lib/utils'
import {
  benchmarks,
  compareStat,
  formValue,
  gameStats,
} from '@/lib/players/stats'

export function SeasonSection({
  season,
  group,
}: {
  season: NonNullable<PlayerOverview['season']>
  group: ReturnType<typeof nbaGroup>
}) {
  const order = [
    'PTS',
    'REB',
    'AST',
    'STL',
    'BLK',
    'FG%',
    '3P%',
    'FT%',
    'PF',
    'TO',
  ]
  const usage = group
    ? season.stats.filter((s) => s.label === 'GP' || s.label === 'MIN')
    : []
  const metrics = season.stats.filter((s) => !usage.includes(s))
  const standard =
    group &&
    order.length === metrics.length &&
    order.every((label) => metrics.some((s) => s.label === label))
  if (standard)
    metrics.sort((a, b) => order.indexOf(a.label) - order.indexOf(b.label))
  const width = standard ? 5 : 4
  // Consecutive stats of a group (Passing, then Rushing) share a grid.
  const groups: Array<{ name: string | null; stats: typeof season.stats }> = []
  for (const stat of metrics) {
    const last = groups.at(-1)
    if (last && last.name === (stat.group ?? null)) last.stats.push(stat)
    else groups.push({ name: stat.group ?? null, stats: [stat] })
  }
  return (
    <Section
      title={group ? 'Season stats' : season.title}
      aside={usage.map((s) => `${s.value} ${s.label}`).join(' · ')}
    >
      {group && (
        <details className="mb-2 text-xs text-muted">
          <summary className="cursor-pointer py-1">
            vs. {benchmarks.season} NBA {group} · Position median
          </summary>
          <p className="py-1 leading-relaxed">
            Strong and weak mark the best and worst thirds for each stat.
            Typical covers the middle third and ties at the cutoffs. Fewer fouls
            and turnovers are better. ESPN regular season:{' '}
            {benchmarks[group].count} {group} with {benchmarks.minGames}+ games,
            and {benchmarks.minAttempts}+ attempts for each shooting percentage.
            Per-game stats aren’t adjusted for minutes.
          </p>
        </details>
      )}
      <div className="flex flex-col gap-2">
        {groups.map((g, gi) => (
          <div key={gi}>
            {g.name && (
              <p className="mb-1 text-3xs text-muted uppercase">{g.name}</p>
            )}
            <ul
              className={cn(
                'grid gap-px overflow-hidden rounded-card border border-border bg-border',
                standard ? 'grid-cols-5' : 'grid-cols-4',
              )}
            >
              {g.stats.map((s, i) => {
                const comparison = compareStat(group, s.label, s.value)
                return (
                  <li
                    key={i}
                    className="flex flex-col items-center gap-0.5 bg-surface px-1 py-2"
                  >
                    <span className="text-3xs text-muted uppercase">
                      {s.label}
                    </span>
                    <span className="text-base font-semibold tabular-nums">
                      {s.value}
                    </span>
                    {comparison && (
                      <>
                        <span className="text-[11px] text-muted tabular-nums">
                          vs {comparison.median.toFixed(1)}
                        </span>
                        <span
                          className={cn(
                            'rounded-full px-1 text-[11px] leading-4 font-semibold',
                            comparison.grade > 0
                              ? 'bg-positive/15 text-positive'
                              : comparison.grade < 0
                                ? 'bg-negative/15 text-negative'
                                : 'text-muted',
                          )}
                        >
                          {comparison.grade > 0
                            ? 'Strong'
                            : comparison.grade < 0
                              ? 'Weak'
                              : 'Typical'}
                        </span>
                      </>
                    )}
                  </li>
                )
              })}
              {/* Fill the last row so the grid's lines stay even. */}
              {Array.from(
                { length: (width - (g.stats.length % width)) % width },
                (_, i) => (
                  <li
                    key={`pad${i}`}
                    className="bg-surface"
                    aria-hidden="true"
                  />
                ),
              )}
            </ul>
          </div>
        ))}
      </div>
    </Section>
  )
}

export function RecentSection({
  recent,
  form,
}: {
  recent: PlayerOverview['recent']
  form: PlayerOverview['form']
}) {
  const timeZone = useTimeZone()
  const lines = recent.map((g) => gameStats(g, form))
  // Basketball's five secondary counts fit as aligned columns. Other sports
  // can include mixed lines like "2-4 · 1 HR"; keep those intact.
  const columns = ['REB', 'AST', 'MIN', 'BLK', 'STL']
  const basketball =
    form?.label === 'PTS' &&
    lines.every(
      (stats) =>
        stats.length === columns.length &&
        columns.every((label) =>
          stats.some((stat) => stat.endsWith(` ${label}`)),
        ),
    )
  return (
    <Section title="Recent games">
      {form && <PlayerForm form={form} recent={recent} />}
      <div className="rail rounded-card border border-border bg-surface">
        <table
          aria-label="Recent game stats"
          className="w-full text-center text-[13px] tabular-nums"
        >
          <thead className="border-b border-border text-3xs text-muted uppercase">
            <tr>
              <th scope="col" className="py-2 pl-2 text-left font-normal">
                Game
              </th>
              {form && (
                <th
                  scope="col"
                  className="bg-foreground/5 px-1 text-foreground"
                >
                  {form.label}
                </th>
              )}
              {basketball ? (
                columns.map((label) => (
                  <th key={label} scope="col" className="px-1 font-normal">
                    {label}
                  </th>
                ))
              ) : (
                <th scope="col" className="pr-2 text-right font-normal">
                  Stats
                </th>
              )}
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {recent.map((g, i) => (
              <tr key={i}>
                <th
                  scope="row"
                  className="py-2 pr-1 pl-2 text-left font-medium"
                >
                  <span className="text-3xs text-muted">
                    {g.date ? numericDate(g.date, timeZone) : ''}
                  </span>{' '}
                  <span className="whitespace-nowrap">
                    {g.home ? 'vs' : '@'} {g.opponent}
                  </span>
                  <span className="block text-[11px] font-normal whitespace-nowrap text-muted">
                    <b className="text-foreground">{g.result}</b> {g.score}
                  </span>
                </th>
                {form && (
                  <td className="bg-foreground/5 px-1 text-base font-bold">
                    {g.value === null ? '—' : formValue(form.label, g.value)}
                  </td>
                )}
                {basketball ? (
                  columns.map((label) => (
                    <td key={label} className="px-1">
                      {
                        lines[i]
                          .find((stat) => stat.endsWith(` ${label}`))
                          ?.split(' ')[0]
                      }
                    </td>
                  ))
                ) : (
                  <td className="px-2 text-right text-xs leading-snug">
                    {lines[i].map((stat, j) => (
                      <span key={j} className="inline-block whitespace-nowrap">
                        {stat}
                        {j < lines[i].length - 1 ? ' ·\u00a0' : ''}
                      </span>
                    ))}
                  </td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </Section>
  )
}

/** "9/28": plain dates are calendar days, the rest instants. */
const numericDate = (date: string, timeZone: string | null) =>
  formatDate(date, timeZone, { month: 'numeric', day: 'numeric' })
