/**
 * The hero stage's geometry, shared by the server-rendered still and the
 * live engine so one hands over to the other without a jump.
 *
 * The stage is a floor tilted steeply away from the viewer (a CSS 3D
 * plane) running back toward a horizon. A point on it is (x, y): x from
 * the rail, y from NOW, growing toward the viewer; z is height above it.
 * Plays stand on the floor facing the camera. The newest lands front and
 * center (slot 0), lit; each landing pushes the rest one slot back, into
 * the lane it was given when it dropped (left and right in turn), smaller
 * and fogged with distance. Lanes and gaps are set so no two plays at
 * rest cover each other's headline, and the farthest stays under the top.
 */

export interface StageLayout {
  /** The stage's height, px. */
  stageH: number
  /** Where the floor's NOW line (y = 0) sits, as a share of the height. */
  floorCenter: number
  /** The camera's height (perspective-origin y), as a share of the height. */
  origin: number
  tilt: number
  perspective: number
  /** The floor plane: its width, and how far it runs behind and before NOW. */
  floorW: number
  floorBack: number
  floorFront: number
  cardW: number
  cardH: number
  /** Slots on the rail; a Play pushed past the last leaves. */
  slots: number
  front: number
  /** How far slot 1 sits behind slot 0, past the gap. */
  back: number
  gap: number
  /** Each slot's distance from the rail. */
  lanes: ReadonlyArray<number>
  /** How much smaller each slot back is drawn, beyond perspective. */
  shrink: number
  /** How much fog each slot back takes. */
  fog: number
}

/** A phone or a tablet, under 64rem: the plays stack up the floor. */
export const COMPACT: StageLayout = {
  stageH: 465,
  floorCenter: 0.685,
  origin: 1.027,
  tilt: 52,
  perspective: 900,
  floorW: 760,
  floorBack: 1300,
  floorFront: 520,
  cardW: 232,
  cardH: 158,
  slots: 3,
  front: 80,
  back: 40,
  gap: 268,
  lanes: [0, 107, 118],
  shrink: 0.1,
  fog: 0.08,
}

/** A desktop: the plays fan out across the floor, the horizon in view. */
export const WIDE: StageLayout = {
  stageH: 554,
  floorCenter: 0.594,
  origin: 0.9155,
  tilt: 62,
  perspective: 1000,
  floorW: 1700,
  floorBack: 2500,
  floorFront: 560,
  cardW: 320,
  cardH: 196,
  slots: 3,
  front: 170,
  back: 40,
  gap: 175,
  lanes: [0, 364, 411],
  shrink: 0.065,
  fog: 0.07,
}

/** The media query that picks WIDE (matches the CSS in styles.css). */
export const WIDE_QUERY = '(min-width: 64rem)'

export interface Point {
  x: number
  y: number
}

/** A Play's lane behind NOW: left or right of the rail. */
export type Lane = -1 | 1

/** The lane of the play dropped `n`th: left and right in turn. */
export const laneOf = (n: number): Lane => (n % 2 === 0 ? -1 : 1)

/** Where slot `k` sits in a lane. */
export function slotPoint(layout: StageLayout, k: number, lane: Lane): Point {
  if (k === 0) return { x: 0, y: layout.front }
  return {
    x: lane * layout.lanes[Math.min(k, layout.lanes.length - 1)],
    y: layout.front - layout.back - (k === 2 ? 1.32 : k) * layout.gap,
  }
}

/** Where a play turned over comes to: in front of everything, centered. */
export function focusPoint(layout: StageLayout): Point {
  return { x: 0, y: layout.front + 40 }
}

/** Fan older plays inward; flatten as a play comes forward for reading. */
export const slotAngle = (l: StageLayout, x: number) =>
  -Math.max(-1, Math.min(1, x / l.lanes[1])) * (l === WIDE ? 21 : 10)

/** How a slot is drawn: its extra shrink and its fog. */
export const slotScale = (layout: StageLayout, k: number) =>
  1 - layout.shrink * k
export const slotFog = (layout: StageLayout, k: number) =>
  Math.min(0.6, layout.fog * k)

/** Where the horizon falls on the stage, px from its top. */
export const horizonOf = (l: StageLayout) =>
  l.stageH * l.origin - l.perspective / Math.tan((l.tilt * Math.PI) / 180)

/** A floor point as a position inside the floor element. */
export const floorX = (l: StageLayout, x: number) => x + l.floorW / 2
export const floorY = (l: StageLayout, y: number) => y + l.floorBack

/**
 * The stage's custom properties for both layouts, so the server renders
 * the right one per width before any script runs (styles.css picks).
 */
export function stageVars(): Record<string, string> {
  const vars: Record<string, string> = {}
  for (const [suffix, l] of [
    ['c', COMPACT],
    ['w', WIDE],
  ] as const) {
    const f = focusPoint(l)
    vars[`--hs-stage-h-${suffix}`] = `${l.stageH}px`
    vars[`--hs-floor-w-${suffix}`] = `${l.floorW}px`
    vars[`--hs-floor-d-${suffix}`] = `${l.floorBack + l.floorFront}px`
    vars[`--hs-floor-back-${suffix}`] = `${l.floorBack}px`
    vars[`--hs-floor-top-${suffix}`] =
      `${Math.round(l.stageH * l.floorCenter - l.floorBack)}px`
    vars[`--hs-origin-${suffix}`] = `${Math.round(l.stageH * l.origin)}px`
    vars[`--hs-horizon-${suffix}`] = `${Math.round(horizonOf(l))}px`
    vars[`--hs-tilt-${suffix}`] = `${l.tilt}deg`
    vars[`--hs-persp-${suffix}`] = `${l.perspective}px`
    vars[`--hs-card-w-${suffix}`] = `${l.cardW}px`
    vars[`--hs-card-h-${suffix}`] = `${l.cardH}px`
    vars[`--hs-fx-${suffix}`] = `${floorX(l, f.x)}px`
    vars[`--hs-fy-${suffix}`] = `${floorY(l, f.y)}px`
    vars[`--hs-spot-x-${suffix}`] = `${floorX(l, 0)}px`
    vars[`--hs-spot-y-${suffix}`] = `${floorY(l, l.front)}px`
  }
  return vars
}

/** A card's resting place in both layouts, as custom properties. */
export function slotVars(k: number, lane: Lane): Record<string, string> {
  const vars: Record<string, string> = {}
  for (const [suffix, l] of [
    ['c', COMPACT],
    ['w', WIDE],
  ] as const) {
    const p = slotPoint(l, k, lane)
    vars[`--hs-turn-${suffix}`] = `${slotAngle(l, p.x)}deg`
    vars[`--hs-x-${suffix}`] = `${floorX(l, p.x)}px`
    vars[`--hs-y-${suffix}`] = `${floorY(l, p.y)}px`
    vars[`--hs-s-${suffix}`] = String(slotScale(l, k))
    vars[`--hs-fog-${suffix}`] = String(slotFog(l, k))
  }
  return vars
}
