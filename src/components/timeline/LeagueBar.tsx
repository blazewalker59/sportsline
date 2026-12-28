import { useNavigate } from '@tanstack/react-router'
import { useEffect, useRef } from 'react'
import { useGoToScope } from './scopeNav'
import { CHIP, CHIP_ON } from './signalClasses'
import type { Scope } from '@/lib/model/scope'
import type { RowItem } from '@/lib/model/leagues'
import {
  RowItemMark,
  rowItemLabel,
  rowItemName,
} from '@/components/brand/RowItemMark'
import { NavGlyph } from '@/components/layout/NavIcon'
import { cn } from '@/lib/utils'
import { useViewer } from '@/lib/viewer/useViewer'

/**
 * The Games tab's filters, in its hero (LiveBoard's ScopeHero): All, the
 * Viewer's Follows, then their Leagues in the order they arranged (college
 * ones covering only what the Viewer opted into), as a row of chips
 * scrolling sideways, the chosen one inked (Signal: never a blue fill). Choosing one is
 * a View Transition to that Scope. With nobody followed there's nothing
 * for Following to show: it's the way to follow someone.
 */
export function LeagueBar({
  scope,
  items,
}: {
  /** The filter showing. */
  scope: Scope
  /** The Viewer's visible Leagues and college groups, in their order. */
  items: ReadonlyArray<RowItem>
}) {
  const goTo = useGoToScope()
  const navigate = useNavigate()
  const { data } = useViewer()
  const follows = (data?.follows.length ?? 0) > 0 || scope === 'following'
  const row = useRef<HTMLDivElement>(null)
  // The chosen one in view, even when it's far along the row.
  useEffect(() => {
    const chip = row.current?.querySelector<HTMLElement>('[aria-current]')
    const strip = row.current
    if (!chip || !strip) return
    const left = chip.offsetLeft - strip.offsetLeft
    if (left + chip.offsetWidth > strip.scrollLeft + strip.clientWidth)
      strip.scrollLeft = left + chip.offsetWidth - strip.clientWidth + 16
    else if (left < strip.scrollLeft) strip.scrollLeft = Math.max(0, left - 16)
  }, [scope])

  return (
    <div
      ref={row}
      className="rail -mx-4 -my-0.5 px-4 py-1 [scrollbar-width:none]"
    >
      <ol className="flex w-max gap-1.5" aria-label="Games shown">
        {(['all', 'following', ...items] as const).map((item) => {
          const selected = item === scope
          return (
            <li key={item}>
              <button
                type="button"
                onClick={() =>
                  item === 'following' && !follows
                    ? void navigate({ to: '/follows' })
                    : goTo(item)
                }
                aria-current={selected ? 'true' : undefined}
                aria-label={
                  item === 'all'
                    ? 'All Leagues'
                    : item === 'following'
                      ? undefined
                      : rowItemName(item)
                }
                className={cn(
                  'flex h-8 min-w-8 items-center justify-center gap-1.5 rounded-control px-2.5 text-3xs font-bold uppercase',
                  CHIP,
                  selected && CHIP_ON,
                )}
              >
                {item === 'all' ? (
                  'All'
                ) : item === 'following' ? (
                  <>
                    <NavGlyph name="follows" className="size-4" />
                    {follows ? 'Following' : 'Follow'}
                  </>
                ) : (
                  <>
                    <RowItemMark item={item} size={16} />
                    {rowItemLabel(item)}
                  </>
                )}
              </button>
            </li>
          )
        })}
      </ol>
    </div>
  )
}
