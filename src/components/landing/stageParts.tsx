/**
 * The hero stage's fixed parts, drawn the same by the still and the live
 * engine: the floor (an aluminum well, dotted, with the Timeline's rail
 * running back from NOW) and the fog that hides its far edge.
 */

import { COMPACT, WIDE, slotPoint } from './stageLayout'

/** Rail marks at the slots' depths, newest first. */
const MARKS = ['Now', '−20s', '−1m', '−2m', '−4m']

export function FloorSurface() {
  return (
    <span aria-hidden="true" className="hs-surface">
      <span className="hs-rail" />
      {MARKS.map((m, k) => (
        <span
          key={m}
          className="hs-mark"
          style={
            {
              '--hs-mark-c': `${slotPoint(COMPACT, k, -1).y + COMPACT.floorD / 2 + 26}px`,
              '--hs-mark-w': `${slotPoint(WIDE, k, -1).y + WIDE.floorD / 2 + 26}px`,
            } as React.CSSProperties
          }
          data-now={k === 0 ? '' : undefined}
        >
          {m}
        </span>
      ))}
    </span>
  )
}

export function Fog() {
  return <span aria-hidden="true" className="hs-fog" />
}
