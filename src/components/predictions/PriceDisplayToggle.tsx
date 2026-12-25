/**
 * Kalshi prices as cents (54¢) or as a payout multiplier after the fee
 * (1.79x). One setting for the app and the Viewer's Agents.
 */

import type { PriceDisplay } from '@/lib/model/price'
import { formatPrice } from '@/lib/model/price'
import { Segmented } from '@/components/signal/Segmented'
import { usePriceDisplay, useSetPriceDisplay } from '@/lib/viewer/useViewer'

/** Each option is the same price as it reads: the choice explains itself. */
const OPTIONS: ReadonlyArray<readonly [PriceDisplay, string, string]> = [
  ['cents', formatPrice(0.54, 'cents'), 'Cents'],
  ['multiplier', formatPrice(0.54, 'multiplier'), 'Multiplier'],
]

export function PriceDisplayToggle() {
  const display = usePriceDisplay()
  const set = useSetPriceDisplay()
  return (
    <section className="flex items-center justify-between gap-3 text-sm">
      <span className="text-muted">Show prices as</span>
      <Segmented
        label="Show prices as"
        value={display}
        options={OPTIONS}
        onChange={(v) => set.mutate(v)}
      />
    </section>
  )
}
