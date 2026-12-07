/**
 * The Live Activity settings screen's data (docs/adr/0014): the settings,
 * what's on the phone, and the test.
 */

import {
  queryOptions,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import {
  getLiveActivity,
  sendLiveActivityTest,
  setLiveActivity,
} from './server'
import type { LiveActivityInput } from './schema'

export function liveActivityQuery() {
  return queryOptions({
    queryKey: ['live-activity'] as const,
    queryFn: () => getLiveActivity(),
    // What's showing changes as games go: keep it fresh while open.
    refetchInterval: 30_000,
    retry: false,
  })
}

const KEY = liveActivityQuery().queryKey

export function useLiveActivity(enabled: boolean) {
  const queryClient = useQueryClient()
  const query = useQuery({ ...liveActivityQuery(), enabled })
  const save = useMutation({
    mutationFn: (data: LiveActivityInput) => setLiveActivity({ data }),
    onSuccess: (view) => queryClient.setQueryData(KEY, view),
  })
  const test = useMutation({
    mutationFn: () => sendLiveActivityTest(),
    onSettled: () => queryClient.invalidateQueries({ queryKey: KEY }),
  })
  return { query, save, test }
}
