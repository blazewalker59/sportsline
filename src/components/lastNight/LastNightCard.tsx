/**
 * Last night (CONTEXT.md) at the top of Games in the morning: the money and
 * each Matchup's score. A tap opens the recap; × puts the card away for
 * that night, on every device.
 */

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { Score, nightScore } from './LastNightParts'
import type { LastNight } from '@/lib/lastNight/server'
import { profitText, toneOf } from '@/components/predictions/PredictionParts'
import { useNow } from '@/components/timeline/format'
import { nightMorning } from '@/lib/lastNight/morning'
import { dismissNight, lastNightQuery } from '@/lib/lastNight/server'
import { cn } from '@/lib/utils'

/** Whether a night's card is up: something happened, and it's still morning. */
export const nightCardUp = (n: LastNight, now: number) =>
  n.eventful && !n.dismissed && now < Date.parse(n.cardUntil)

export function LastNightCard({ today }: { today: string }) {
  const queryClient = useQueryClient()
  // The server's clock until there's the browser's: it comes with the page,
  // so it never pushes what's being read down.
  const now = useNow() ?? Date.now()
  const { data } = useQuery({
    ...lastNightQuery(today),
    enabled: nightMorning(now),
  })
  const dismiss = useMutation({
    mutationFn: (sportsDay: string) => dismissNight({ data: { sportsDay } }),
    onMutate: () => {
      queryClient.setQueryData(lastNightQuery(today).queryKey, (was) =>
        was ? { ...was, dismissed: true } : was,
      )
    },
  })
  if (!data || !nightCardUp(data, now)) return null
  const money =
    data.predictions && data.predictions.rows.length > 0
      ? data.predictions.total
      : null
  const matchups = data.matchups ?? []
  return (
    <section
      aria-label="Last night"
      className="relative mb-3 overflow-hidden rounded-card bg-surface"
    >
      <Link to="/last-night" className="block">
        <span className="flex items-center px-4 pt-3.5 pb-3">
          <span className="min-w-0 flex-1">
            <span className="block text-[15px] font-semibold">Last night</span>
            {money !== null && (
              <span
                className={cn(
                  'block text-4xl leading-tight font-bold tracking-tight tabular-nums',
                  toneOf(money),
                )}
              >
                {profitText({ dollars: money, percent: null }, 'dollars')}
              </span>
            )}
          </span>
          <svg
            viewBox="0 0 24 24"
            aria-hidden="true"
            className={cn(
              'size-5 shrink-0 fill-none stroke-muted stroke-2',
              // Under the ×, never behind it.
              money === null ? 'mr-9' : 'mt-7',
            )}
          >
            <path d="m9 6 6 6-6 6" />
          </svg>
        </span>
        {matchups.length > 0 && (
          <span className="well grid auto-cols-fr grid-flow-col divide-x divide-border">
            {matchups.slice(0, 3).map((m) => (
              <span key={m.leagueId} className="min-w-0 px-4 py-2.5">
                <span className="block truncate font-label text-3xs text-muted uppercase">
                  {m.league}
                </span>
                <Score
                  {...nightScore(m)}
                  className="text-[15px] font-bold whitespace-nowrap"
                />
              </span>
            ))}
          </span>
        )}
      </Link>
      <button
        type="button"
        aria-label="Dismiss Last night"
        onClick={() => dismiss.mutate(data.sportsDay)}
        className="absolute top-0 right-0 flex size-11 items-center justify-center text-lg leading-none text-muted hover:text-foreground"
      >
        ×
      </button>
    </section>
  )
}
