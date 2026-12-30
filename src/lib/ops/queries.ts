/** The admin screen's queries: each key with its fetch and timing. */

import { infiniteQueryOptions, queryOptions } from '@tanstack/react-query'
import {
  getAccounts,
  getOpsHealth,
  getSignUpList,
  getUsageTotals,
} from './server'

/** Asked for before the page opens: no answer, no page (routes/admin). */
export function usageTotalsQuery() {
  return queryOptions({
    queryKey: ['admin', 'totals'] as const,
    queryFn: () => getUsageTotals(),
    staleTime: 5 * 60_000,
    retry: false,
  })
}

export function accountsQuery() {
  return infiniteQueryOptions({
    queryKey: ['admin', 'accounts'] as const,
    queryFn: ({ pageParam }) => getAccounts({ data: { before: pageParam } }),
    initialPageParam: undefined as number | undefined,
    getNextPageParam: (last) => last.next ?? undefined,
    staleTime: 5 * 60_000,
  })
}

export function signUpListQuery() {
  return queryOptions({
    queryKey: ['admin', 'sign-up-list'] as const,
    queryFn: () => getSignUpList(),
    staleTime: 60_000,
  })
}

export function opsHealthQuery() {
  return queryOptions({
    queryKey: ['admin', 'health'] as const,
    queryFn: () => getOpsHealth(),
    refetchInterval: 60_000,
  })
}
