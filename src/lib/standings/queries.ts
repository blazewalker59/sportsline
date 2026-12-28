/** A League's Standings query: its key with its fetch and timing. */

import { queryOptions } from '@tanstack/react-query'
import { getStandings } from './server'
import type { League } from '@/lib/model/types'

export function standingsQuery(league: League) {
  return queryOptions({
    queryKey: ['standings', league] as const,
    queryFn: () => getStandings({ data: { league } }),
    // As long as the server keeps them.
    staleTime: 5 * 60_000,
  })
}
