/** A Player on the client: their page, their sheet and their season. */

import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import {
  playerDetailQuery,
  playerFirstPageQuery,
  playerPagesQuery,
  playerRostersQuery,
} from './queries'
import { useFantasyConnected } from '@/lib/fantasy/useFantasy'

export function usePlayerPages(playerId: string) {
  return useInfiniteQuery(playerPagesQuery(playerId))
}

export function usePlayerFirstPage(playerId: string) {
  return useQuery(playerFirstPageQuery(playerId))
}

export function usePlayerDetail(playerId: string) {
  return useQuery(playerDetailQuery(playerId))
}

/** Who has them in the Viewer's Fantasy leagues, once there are any. */
export function usePlayerRosters(playerId: string) {
  const { connected } = useFantasyConnected()
  return useQuery({ ...playerRostersQuery(playerId), enabled: connected })
}
