import { createFileRoute } from '@tanstack/react-router'
import { RouteErrorPanel } from '@/components/layout/RouteStates'
import { LastNightScreen } from '@/components/lastNight/LastNightScreen'

export const Route = createFileRoute('/last-night')({
  component: LastNightScreen,
  errorComponent: RouteErrorPanel,
})
