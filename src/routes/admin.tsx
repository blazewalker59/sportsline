import { createFileRoute } from '@tanstack/react-router'
import { RouteErrorPanel } from '@/components/layout/RouteStates'
import { AdminScreen } from '@/components/admin/AdminScreen'
import { usageTotalsQuery } from '@/lib/ops/queries'

export const Route = createFileRoute('/admin')({
  // The server answers only the owner (docs/adr/0020). For anyone else this
  // is a not-found, left to the root: what any unknown address gets.
  beforeLoad: async ({ context }) => {
    await context.queryClient.ensureQueryData(usageTotalsQuery())
  },
  component: AdminScreen,
  errorComponent: RouteErrorPanel,
})
