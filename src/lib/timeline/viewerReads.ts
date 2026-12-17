/**
 * The Viewer reads a Timeline page's Scope (./scopes) and Stakes
 * (./stakesRead) both make: the Kalshi, ESPN and Sleeper connections and
 * the Fantasy leagues. Made for one read of one Viewer and dropped with it,
 * each is read at most once, when first asked for, and both sides share
 * its answer (or its failure). Nothing outlives the read, so the next one
 * reads afresh. Server-only.
 */

import type { ViewerContext } from '@/lib/viewer/context'
import type { KalshiConnection } from '@/lib/kalshi/read'
import type {
  EspnConnection,
  FantasyLeagueView,
  SleeperConnection,
} from '@/lib/fantasy/read'
import { readKalshiConnection } from '@/lib/kalshi/read'
import {
  readEspnConnection,
  readFantasyLeagues,
  readSleeperConnection,
} from '@/lib/fantasy/read'

type Reader = Pick<ViewerContext, 'db' | 'viewer'>

export interface ViewerReads {
  kalshi: () => Promise<KalshiConnection | null>
  espn: () => Promise<EspnConnection | null>
  sleeper: () => Promise<SleeperConnection | null>
  fantasyLeagues: () => Promise<Array<FantasyLeagueView>>
}

/** Each read once, on first use, for this Viewer and this read only. */
export function viewerReads(reader: Reader): ViewerReads {
  const once = <T>(read: () => Promise<T>) => {
    let pending: Promise<T> | undefined
    return () => (pending ??= read())
  }
  return {
    kalshi: once(() => readKalshiConnection(reader)),
    espn: once(() => readEspnConnection(reader)),
    sleeper: once(() => readSleeperConnection(reader)),
    fantasyLeagues: once(() => readFantasyLeagues(reader)),
  }
}
