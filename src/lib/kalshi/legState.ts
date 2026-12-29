/**
 * Where a Leg stands by its market's result: the one rule, for every place
 * that reads one. Pure.
 */

/**
 * `between`: its market settled at a value that is neither ("scalar": a
 * Player who never played), so it's over but neither won nor lost, and the
 * Combo pays that share.
 */
export type LegState = 'pending' | 'won' | 'lost' | 'between'

export function legState(
  side: 'yes' | 'no',
  result: string | null | undefined,
): LegState {
  if (result === 'yes' || result === 'no')
    return result === side ? 'won' : 'lost'
  return result === 'scalar' ? 'between' : 'pending'
}

/**
 * The same as the API sends it. `status` keeps the three values installed
 * apps know; one settled in between is `pending` with `settled` beside it.
 */
export function legStatus(
  side: 'yes' | 'no',
  result: string | null | undefined,
): { status: 'pending' | 'won' | 'lost'; settled?: 'between' } {
  const state = legState(side, result)
  return state === 'between'
    ? { status: 'pending', settled: 'between' }
    : { status: state }
}
