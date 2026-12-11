/**
 * The hero stage's fixed parts, drawn the same by the still and the live
 * engine: the floor (an aluminum deck ruled in a grid that runs back to
 * the horizon, the Timeline's rail down its middle, marked from NOW), the
 * spot on the newest play, and the haze the far end fades into.
 */

import { COMPACT, WIDE, floorY, slotPoint } from './stageLayout'
import type { StageLayout } from './stageLayout'

/**
 * How far in front of a slot its mark sits: NOW clears the landing play's
 * contact shadow (half its depth, plus room), the rest sit just ahead.
 */
const markGap = (l: StageLayout, k: number) =>
  k === 0 ? Math.round(l.cardW * 0.17 + 44) : 30

/** Rail marks at the slots' depths, newest first. */
const MARKS = ['Now', '−20s', '−1m', '−2m', '−4m']

export function FloorSurface() {
  return (
    <>
      <span aria-hidden="true" className="hs-surface">
        <span className="hs-rail" />
        {MARKS.map((m, k) => (
          <span
            key={m}
            className="hs-mark"
            style={
              {
                '--hs-mark-c': `${floorY(COMPACT, slotPoint(COMPACT, k, -1).y) + markGap(COMPACT, k)}px`,
                '--hs-mark-w': `${floorY(WIDE, slotPoint(WIDE, k, -1).y) + markGap(WIDE, k)}px`,
                display: k >= COMPACT.slots ? 'var(--hs-mark-far)' : undefined,
              } as React.CSSProperties
            }
            data-now={k === 0 ? '' : undefined}
          >
            {m}
          </span>
        ))}
      </span>
      <span aria-hidden="true" className="hs-spot" />
    </>
  )
}

/** The sky above the horizon and the haze the floor runs into. */
export function Fog() {
  return <span aria-hidden="true" className="hs-fog" />
}
