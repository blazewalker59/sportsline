/**
 * A combo's won Legs fold to a bar each. Which one is which, wherever a
 * refresh puts it. Pure.
 */

import type { LegView, PredictionView } from '@/lib/kalshi/predictionViews'

/** Only its green bar until the Viewer opens it: a combo's Leg that's won. */
export const legFolds = (
  p: Pick<PredictionView, 'kind'>,
  leg: Pick<LegView, 'status' | 'settled'>,
) => p.kind === 'combo' && leg.status === 'won' && !leg.settled

/** A key for each Leg, in order: two just alike differ by which is first. */
export function legKeys(p: Pick<PredictionView, 'id' | 'legs'>): Array<string> {
  const seen = new Map<string, number>()
  return p.legs.map((l) => {
    const key = [p.id, l.eventTicker ?? l.game?.id, l.side, l.title].join('|')
    const nth = seen.get(key) ?? 0
    seen.set(key, nth + 1)
    return `${key}|${nth}`
  })
}
