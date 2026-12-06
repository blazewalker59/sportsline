/**
 * A table (or anything wide) that scrolls sideways and says so: an edge
 * fade on each side that still has more, and on the right a key that
 * steps a page over, so columns past the edge are never hidden behind an
 * unmarked scroll. The left fade starts after a sticky first column
 * (`[data-sticky-col]`), so it never covers the names. Nothing shows when
 * everything fits.
 *
 * The scroller is a focusable region, so arrow keys scroll it from the
 * keyboard.
 */

import { useCallback, useEffect, useRef, useState } from 'react'
import { cn } from '@/lib/utils'

type Edges = { left: boolean; right: boolean; inset: number }

/** Within this of an end counts as at it (subpixel scroll positions). */
const SLACK = 2

export function ScrollX({
  label,
  className,
  children,
}: {
  /** What a screen reader calls the region: "Lineup box score". */
  label: string
  className?: string
  children: React.ReactNode
}) {
  const ref = useRef<HTMLDivElement>(null)
  const [edges, setEdges] = useState<Edges>({
    left: false,
    right: false,
    inset: 0,
  })
  const measure = useCallback(() => {
    const el = ref.current
    if (!el) return
    const max = el.scrollWidth - el.clientWidth
    const sticky = el.querySelector<HTMLElement>('[data-sticky-col]')
    const next: Edges = {
      left: max > SLACK && el.scrollLeft > SLACK,
      right: max > SLACK && el.scrollLeft < max - SLACK,
      inset: sticky?.offsetWidth ?? 0,
    }
    setEdges((prev) =>
      prev.left === next.left &&
      prev.right === next.right &&
      prev.inset === next.inset
        ? prev
        : next,
    )
  }, [])
  useEffect(() => {
    const el = ref.current
    if (!el) return
    measure()
    el.addEventListener('scroll', measure, { passive: true })
    const ro =
      typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure)
    ro?.observe(el)
    if (el.firstElementChild) ro?.observe(el.firstElementChild)
    return () => {
      el.removeEventListener('scroll', measure)
      ro?.disconnect()
    }
  }, [measure])
  // New rows or columns (another side, another day) change the width.
  useEffect(measure)
  const step = () => {
    const el = ref.current
    if (!el) return
    el.scrollBy({
      left: Math.max(80, (el.clientWidth - edges.inset) * 0.8),
      behavior: 'smooth',
    })
  }
  return (
    <div
      className={cn('relative min-w-0', className)}
      data-scroll-x=""
      data-more-left={edges.left ? '' : undefined}
      data-more-right={edges.right ? '' : undefined}
    >
      <div
        ref={ref}
        role="region"
        aria-label={label}
        tabIndex={0}
        className="overflow-x-auto overscroll-x-contain rounded-[inherit] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-foreground"
      >
        {children}
      </div>
      <span
        aria-hidden="true"
        data-fade="left"
        className={cn(
          'pointer-events-none absolute inset-y-0 z-30 w-6 bg-gradient-to-r from-surface to-transparent transition-opacity duration-150',
          edges.left ? 'opacity-100' : 'opacity-0',
        )}
        style={{ left: edges.inset }}
      />
      <span
        aria-hidden="true"
        data-fade="right"
        className={cn(
          'pointer-events-none absolute inset-y-0 right-0 z-30 w-10 rounded-r-[inherit] bg-gradient-to-l from-surface via-surface/70 to-transparent transition-opacity duration-150',
          edges.right ? 'opacity-100' : 'opacity-0',
        )}
      />
      {edges.right && (
        <button
          type="button"
          onClick={step}
          // The region scrolls with arrow keys; this is for the pointer.
          tabIndex={-1}
          aria-label="More columns"
          title="More columns"
          className="key absolute top-1.5 right-1.5 z-40 flex size-6 items-center justify-center rounded-full p-0 text-xs leading-none"
        >
          <span aria-hidden="true">›</span>
        </button>
      )}
    </div>
  )
}
