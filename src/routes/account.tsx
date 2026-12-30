import { createFileRoute } from '@tanstack/react-router'
import { RouteErrorPanel } from '@/components/layout/RouteStates'
import { AccountScreen } from '@/components/account/AccountScreen'

export const Route = createFileRoute('/account')({
  component: AccountScreen,
  errorComponent: RouteErrorPanel,
})
