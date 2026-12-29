/** How a night's scores read, on its card and in its recap. */

import type { LastNight } from '@/lib/lastNight/server'
import { pts } from '@/components/fantasy/format'
import { cn } from '@/lib/utils'

export type NightMatchup = NonNullable<LastNight['matchups']>[number]

/** Points to a tenth, or categories won. */
export const nightFigure = (m: NightMatchup, n: number) =>
  m.categories ? String(n) : pts(n)

export const nightScore = (m: NightMatchup) => ({
  mine: nightFigure(m, m.mine.score),
  opponent: nightFigure(m, m.opponent.score),
  ahead: Math.sign(m.mine.score - m.opponent.score),
})

/** Both sides' scores, whoever's behind dimmed. */
export function Score({
  mine,
  opponent,
  ahead,
  className,
}: ReturnType<typeof nightScore> & { className?: string }) {
  return (
    <span className={cn('tabular-nums', className)}>
      <span className={cn(ahead < 0 && 'text-muted')}>{mine}</span>
      <span className="text-muted"> – </span>
      <span className={cn(ahead > 0 && 'text-muted')}>{opponent}</span>
    </span>
  )
}
