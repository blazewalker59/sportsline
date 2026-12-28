import { createFileRoute, notFound } from '@tanstack/react-router'
import * as z from 'zod/mini'
import { NotFoundPanel, RouteErrorPanel } from '@/components/layout/RouteStates'
import { StandingsScreen } from '@/components/standings/StandingsScreen'
import { LEAGUES } from '@/lib/model/types'
import { warm } from '@/lib/routeLoad'
import { standingsQuery } from '@/lib/standings/queries'

const leagueOf = (value: string) => LEAGUES.find((l) => l === value)

const search = z.object({
  /** The Team they were opened from: marked, its conference first. */
  team: z.catch(z.optional(z.string().check(z.maxLength(200))), undefined),
})

export const Route = createFileRoute('/standings/$league')({
  validateSearch: search,
  // Only warms the cache in the browser: the screen shows its own loading.
  loader: async ({ context, params }) => {
    const league = leagueOf(params.league)
    if (!league) throw notFound()
    if (!context.viewerState?.viewer) return
    await warm(context.queryClient.prefetchQuery(standingsQuery(league)))
  },
  component: function StandingsRoute() {
    const league = leagueOf(Route.useParams().league)
    const { team } = Route.useSearch()
    if (!league) return <NotFoundPanel what="league" />
    return <StandingsScreen key={league} league={league} teamId={team} />
  },
  errorComponent: RouteErrorPanel,
  notFoundComponent: () => <NotFoundPanel what="league" />,
})
