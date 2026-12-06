/**
 * Under a bubble: what the play did for the Viewer, as the server read it
 * (the item's `stakes`, src/lib/timeline/stakes.ts). Whose Fantasy Starter
 * it named, and which of their open Predictions' Legs it moved, with the
 * Leg's count. Only where a StakesProvider says so (the Timeline).
 */

import { createContext, useContext } from 'react'
import type { TimelineItem } from '@/lib/model/timeline'
import { marginText, progressShare } from '@/lib/kalshi/props'
import { cn } from '@/lib/utils'

const Stakes = createContext(false)

/** Show the plays' Stakes under them (the Timeline does). */
export function StakesProvider({ children }: { children: React.ReactNode }) {
  return <Stakes.Provider value>{children}</Stakes.Provider>
}

export function StakeTags({
  item,
  align,
}: {
  item: TimelineItem
  align: 'left' | 'right'
}) {
  const shown = useContext(Stakes)
  if (!shown || !item.stakes) return null
  const { fantasy, legs } = item.stakes
  return (
    <span
      className={cn(
        'flex flex-wrap gap-x-3 gap-y-1 px-1.5 font-label text-3xs leading-tight',
        align === 'right' ? 'justify-end' : 'justify-start',
      )}
    >
      {fantasy && (
        <span
          data-stake={fantasy.side}
          className={cn(
            'inline-flex items-center gap-1.5',
            // Orange is the Viewer's own; an opponent's stays in ink.
            fantasy.side === 'mine' ? 'text-live' : 'text-notable',
          )}
        >
          <Dot mine={fantasy.side === 'mine'} />
          {fantasy.side === 'mine' ? '★ Your starter' : 'Opponent'} ·{' '}
          {fantasy.names.join(', ')}
        </span>
      )}
      {legs.map(({ prediction, leg }, i) => (
        <span
          key={`${prediction.id}:${i}`}
          data-stake="leg"
          className="inline-flex items-center gap-1.5 text-live tabular-nums"
        >
          <Dot mine />
          {leg.title}
          {leg.progress && (
            <>
              <span>
                {leg.progress.margin
                  ? marginText(leg.progress.current)
                  : `${leg.progress.current}/${leg.progress.target}`}
              </span>
              <LegMeter share={progressShare(leg.progress)} />
            </>
          )}
        </span>
      ))}
    </span>
  )
}

function Dot({ mine }: { mine: boolean }) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        'size-1.5 shrink-0 rounded-full',
        mine ? 'bg-signal' : 'bg-notable',
      )}
    />
  )
}

/** A Leg's Progress as a tiny segmented meter (Signal's Meter, in small). */
function LegMeter({ share }: { share: number }) {
  const segments = 6
  const filled = Math.round(Math.min(1, Math.max(0, share)) * segments)
  return (
    <span aria-hidden="true" className="inline-grid grid-cols-6 gap-px">
      {Array.from({ length: segments }, (_, i) => (
        <span
          key={i}
          className="meter-seg h-1.5 w-1"
          data-on={i < filled ? '' : undefined}
          data-edge={i === filled - 1 ? '' : undefined}
        />
      ))}
    </span>
  )
}
