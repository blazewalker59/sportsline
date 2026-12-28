/**
 * Where a Team stands, on its page: "7th in West · 2nd in Northwest ·
 * 11th overall", the way to its League's Standings. Nothing until it's
 * known.
 */

import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import type { League } from '@/lib/model/types'
import type { Standings } from '@/lib/standings/server'
import { standingsQuery } from '@/lib/standings/queries'

const ENDINGS: Partial<Record<Intl.LDMLPluralRule, string>> = {
  one: 'st',
  two: 'nd',
  few: 'rd',
}
const RULES = new Intl.PluralRules('en', { type: 'ordinal' })
const ordinal = (n: number) => `${n}${ENDINGS[RULES.select(n)] ?? 'th'}`

export function placeText(t: Standings['teams'][number]): string {
  return [
    t.conference && `${ordinal(t.conference.rank)} in ${t.conference.name}`,
    t.division && `${ordinal(t.division.rank)} in ${t.division.name}`,
    t.overallRank && `${ordinal(t.overallRank)} overall`,
  ]
    .filter(Boolean)
    .join(' · ')
}

export function TeamStanding({
  league,
  teamId,
}: {
  league: League
  teamId: string
}) {
  const { data } = useQuery(standingsQuery(league))
  const team = data?.teams.find((t) => t.teamId === teamId)
  const place = team && placeText(team)
  if (!place) return null
  return (
    <Link
      to="/standings/$league"
      params={{ league }}
      search={{ team: teamId }}
      data-team-standing=""
      className="mb-5 flex min-h-11 items-center gap-3 rounded-card border border-border bg-surface px-4 py-2.5 text-sm font-semibold hover:bg-notice"
    >
      <span className="min-w-0 flex-1">
        <span className="sr-only">Standings: </span>
        {place}
      </span>
      <span aria-hidden="true" className="text-muted">
        ›
      </span>
    </Link>
  )
}
