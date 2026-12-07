import { createFileRoute } from '@tanstack/react-router'
import { RouteErrorPanel } from '@/components/layout/RouteStates'
import { LiveActivityScreen } from '@/components/liveActivity/LiveActivityScreen'

export const Route = createFileRoute('/live-activity')({
  component: LiveActivityScreen,
  errorComponent: RouteErrorPanel,
})
