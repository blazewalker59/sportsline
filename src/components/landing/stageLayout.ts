/**
 * The hero stage's geometry, shared by the server-rendered still and the
 * live engine so one hands over to the other without a jump.
 *
 * The stage is a floor tilted away from the viewer (a CSS 3D plane). A
 * point on it is (x, y) from its center, y growing toward the viewer, and
 * z is height above it. Plays stand on the floor facing the camera. The
 * newest lands front and center (slot 0); each landing pushes the rest one
 * slot back along the rail, into the lane it was given when it dropped
 * (left and right in turn), so the pile zig-zags back into the distance.
 */

export interface StageLayout {
  /** The stage's height, px. */
  stageH: number
  /** The floor plane's size, px. */
  floorW: number
  floorD: number
  /** Where the floor's center sits, as a share of the stage's height. */
  floorCenter: number
  /** The floor's tilt away from the viewer, degrees. */
  tilt: number
  perspective: number
  cardW: number
  cardH: number
  /** Slots on the rail; a Play pushed past the last leaves. */
  slots: number
  front: number
  gap: number
  spread: number
}

/** A phone, under 40rem. */
export const COMPACT: StageLayout = {
  stageH: 440,
  floorW: 640,
  floorD: 1200,
  floorCenter: 0.76,
  tilt: 54,
  perspective: 1000,
  cardW: 214,
  cardH: 148,
  slots: 4,
  front: 70,
  gap: 150,
  spread: 72,
}

export const WIDE: StageLayout = {
  stageH: 620,
  floorW: 1200,
  floorD: 1600,
  floorCenter: 0.74,
  tilt: 55,
  perspective: 1300,
  cardW: 264,
  cardH: 166,
  slots: 5,
  front: 90,
  gap: 150,
  spread: 190,
}

/** The media query that picks WIDE (matches the CSS in styles.css). */
export const WIDE_QUERY = '(min-width: 40rem)'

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
  const dir = lane
  return {
    x: dir * (layout.spread + k * layout.spread * 0.12),
    y: layout.front - 40 - k * layout.gap,
  }
}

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
    vars[`--hs-stage-h-${suffix}`] = `${l.stageH}px`
    vars[`--hs-floor-w-${suffix}`] = `${l.floorW}px`
    vars[`--hs-floor-d-${suffix}`] = `${l.floorD}px`
    vars[`--hs-floor-top-${suffix}`] =
      `${Math.round(l.stageH * l.floorCenter - l.floorD / 2)}px`
    vars[`--hs-tilt-${suffix}`] = `${l.tilt}deg`
    vars[`--hs-persp-${suffix}`] = `${l.perspective}px`
    vars[`--hs-card-w-${suffix}`] = `${l.cardW}px`
    vars[`--hs-card-h-${suffix}`] = `${l.cardH}px`
  }
  return vars
}

/** A card's resting place in both layouts, as custom properties. */
export function slotVars(k: number, lane: Lane): Record<string, string> {
  const c = slotPoint(COMPACT, k, lane)
  const w = slotPoint(WIDE, k, lane)
  return {
    '--hs-x-c': `${c.x + COMPACT.floorW / 2}px`,
    '--hs-y-c': `${c.y + COMPACT.floorD / 2}px`,
    '--hs-x-w': `${w.x + WIDE.floorW / 2}px`,
    '--hs-y-w': `${w.y + WIDE.floorD / 2}px`,
  }
}
