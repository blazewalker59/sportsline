import benchmarks from './nbaBenchmarks.json'
import type { PlayerOverview } from '@/lib/model/types'

export { benchmarks }

export function nbaGroup(position: string | null) {
  switch (position?.toUpperCase().split(/[-/]/)[0]) {
    case 'G':
    case 'PG':
    case 'SG':
    case 'GUARD':
      return 'guards'
    case 'F':
    case 'SF':
    case 'PF':
    case 'FORWARD':
      return 'forwards'
    case 'C':
    case 'CENTER':
      return 'centers'
    default:
      return null
  }
}

/** Compare the displayed precision. Keep ties at the cutoffs in the middle. */
export function compareStat(
  group: ReturnType<typeof nbaGroup>,
  label: string,
  raw: string,
) {
  if (!group || !/^\d+(\.\d+)?%?$/.test(raw)) return null
  const ranges: Record<string, Array<number>> = benchmarks[group].ranges
  if (!Object.hasOwn(ranges, label)) return null
  const [low, median, high] = ranges[label]
  const value = Number(raw.replace('%', ''))
  // ESPN also reports 0% when there were no attempts.
  if (label.endsWith('%') && value === 0) return null
  const direction = label === 'PF' || label === 'TO' ? -1 : 1
  const grade = (value > high ? 1 : value < low ? -1 : 0) * direction
  return { median, grade }
}

export function formValue(label: string, v: number) {
  return label.includes('%')
    ? v.toFixed(3).replace(/^0/, '')
    : Number.isInteger(v)
      ? String(v)
      : v.toFixed(1)
}

/** Keep the headline in its own column even when the source truncates the line. */
export function gameStats(
  game: PlayerOverview['recent'][number],
  form: PlayerOverview['form'],
) {
  const stats = game.line.split(' · ').filter(Boolean)
  if (!form) return stats
  const label = form.label.endsWith('yds') ? 'YDS' : form.label
  return stats.filter((stat) => !stat.endsWith(` ${label}`))
}
