/**
 * A row (or grid) of tiles, cards or chips as one roving group: Tab
 * enters it once, on the chosen item (`aria-current`) or the last one
 * focused, and leaves it; ← → move one item, ↑ ↓ one row (by where the
 * items sit, so a wrapping grid works), Home and End go to the ends.
 * Items are its `[data-rove]` descendants. Return and Space are the
 * buttons' own.
 */

import { useCallback, useEffect, useRef } from 'react'

const ITEM = '[data-rove]'

function items(root: HTMLElement): Array<HTMLElement> {
  return [...root.querySelectorAll<HTMLElement>(ITEM)]
}

/** One tab stop: the focused item, else the chosen one, else the first. */
function settle(root: HTMLElement, last: HTMLElement | null) {
  const all = items(root)
  if (all.length === 0) return
  const stop =
    all.find((el) => el === document.activeElement) ??
    (last && all.includes(last) ? last : null) ??
    all.find((el) => el.getAttribute('aria-current') === 'true') ??
    all[0]
  for (const el of all) el.tabIndex = el === stop ? 0 : -1
}

/** The item a row up or down from `from`: the nearest by its middle. */
function rowNeighbor(
  all: Array<HTMLElement>,
  from: HTMLElement,
  down: boolean,
): HTMLElement | null {
  const r = from.getBoundingClientRect()
  const mid = r.left + r.width / 2
  let best: HTMLElement | null = null
  let bestScore = Infinity
  for (const el of all) {
    if (el === from) continue
    const q = el.getBoundingClientRect()
    const dy = down ? q.top - r.top : r.top - q.top
    if (dy < Math.max(4, r.height / 2)) continue
    const score = dy * 4 + Math.abs(q.left + q.width / 2 - mid)
    if (score < bestScore) {
      bestScore = score
      best = el
    }
  }
  return best
}

export function useRovingFocus<T extends HTMLElement>() {
  const node = useRef<T | null>(null)
  const last = useRef<HTMLElement | null>(null)
  const cleanup = useRef<(() => void) | null>(null)
  const ref = useCallback((el: T | null) => {
    cleanup.current?.()
    cleanup.current = null
    node.current = el
    if (!el) return
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const all = items(el)
      const at = all.indexOf(document.activeElement as HTMLElement)
      if (at < 0) return
      let next: HTMLElement | null = null
      switch (e.key) {
        case 'ArrowRight':
          next = all[Math.min(all.length - 1, at + 1)]
          break
        case 'ArrowLeft':
          next = all[Math.max(0, at - 1)]
          break
        case 'ArrowDown':
        case 'ArrowUp': {
          next = rowNeighbor(all, all[at], e.key === 'ArrowDown')
          // A single row: ↑ ↓ are the page's (or the list keys').
          if (!next) return
          break
        }
        case 'Home':
          next = all[0]
          break
        case 'End':
          next = all[all.length - 1]
          break
        default:
          return
      }
      e.preventDefault()
      // Handled here: the app's list keys (J/K, arrows) leave it alone.
      e.stopPropagation()
      next.focus()
      next.scrollIntoView?.({ block: 'nearest', inline: 'nearest' })
    }
    const onFocus = (e: FocusEvent) => {
      const t = e.target as HTMLElement
      if (t.matches(ITEM)) {
        last.current = t
        settle(el, t)
      }
    }
    el.addEventListener('keydown', onKey)
    el.addEventListener('focusin', onFocus)
    settle(el, last.current)
    cleanup.current = () => {
      el.removeEventListener('keydown', onKey)
      el.removeEventListener('focusin', onFocus)
    }
  }, [])
  // Items come and go with the data: keep exactly one tab stop.
  useEffect(() => {
    if (node.current) settle(node.current, last.current)
  })
  return ref
}
