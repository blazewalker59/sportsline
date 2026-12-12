/**
 * The Landing's hero: a tilted floor where key plays land, the Timeline
 * running back from NOW. The server renders a still of it (three plays at
 * rest, each one a toggle that turns it over), so it paints with the
 * page; after first paint the live engine (StageEngine, its own chunk)
 * takes over the same scene and the plays start dropping. With reduced
 * motion the still stays: no drops, no shake, the turn instant.
 */

import { useEffect, useState, useSyncExternalStore } from 'react'
import { PlayFaces } from './PlayCard'
import { PLAYS } from './plays'
import { laneOf, slotVars, stageVars } from './stageLayout'
import { FloorSurface, Scoreboard } from './stageParts'
import type { ComponentType } from 'react'
import type { StageEngineProps } from './StageEngine'
import type { DemoPlay } from './plays'
import { cn } from '@/lib/utils'

const REDUCED = '(prefers-reduced-motion: reduce)'

function subscribe(onChange: () => void) {
  const mq = window.matchMedia(REDUCED)
  mq.addEventListener('change', onChange)
  return () => mq.removeEventListener('change', onChange)
}

/** The visitor's reduced-motion setting; the server assumes motion is fine. */
export function useReducedMotion(): boolean {
  return useSyncExternalStore(
    subscribe,
    () => window.matchMedia(REDUCED).matches,
    () => false,
  )
}

/** The still's plays, newest first: a game-turner front and center. */
const STILL: ReadonlyArray<DemoPlay> = [PLAYS[2], PLAYS[1], PLAYS[0]]
/** Where the live drops pick up. */
const NEXT = 3

const STAGE_VARS = stageVars() as React.CSSProperties

type Engine = ComponentType<StageEngineProps>

/** Load the engine once the page has painted and the main thread is idle. */
function useEngine(enabled: boolean): Engine | null {
  const [engine, setEngine] = useState<Engine | null>(null)
  useEffect(() => {
    if (!enabled) return
    let cancelled = false
    const load = () => {
      import('./StageEngine').then(
        (m) => {
          if (!cancelled) setEngine(() => m.StageEngine)
        },
        // The still stays: it's a whole hero on its own.
        () => {},
      )
    }
    const idle =
      window.requestIdleCallback ??
      ((cb: () => void) => window.setTimeout(cb, 200))
    const frame = requestAnimationFrame(() => idle(load, { timeout: 1500 }))
    return () => {
      cancelled = true
      cancelAnimationFrame(frame)
    }
  }, [enabled])
  return enabled ? engine : null
}

export function HeroStage({ className }: { className?: string }) {
  const reduced = useReducedMotion()
  const Engine = useEngine(!reduced)
  return (
    <div
      role="group"
      aria-label="Key plays, illustrative"
      className={cn('hs-stage', className)}
      style={STAGE_VARS}
      data-live={Engine ? '' : undefined}
    >
      {Engine ? (
        <Engine plays={PLAYS} still={STILL} next={NEXT} />
      ) : (
        <StillStage />
      )}
      <span className="hs-label">
        {/* Ink, not orange: these plays aren't live. */}
        <span aria-hidden="true" className="led led-ink" />
        Illustrative plays
      </span>
    </div>
  )
}

function StillStage() {
  const [open, setOpen] = useState<string | null>(null)
  return (
    <div
      className="absolute inset-0"
      onKeyDown={(e) => {
        if (e.key === 'Escape') setOpen(null)
      }}
    >
      <div className="hs-shake">
        <div className="hs-floor is-still">
          <FloorSurface />
          {STILL.map((play, k) => (
            <StillCard
              key={play.id}
              play={play}
              slot={k}
              open={open === play.id}
              onToggle={() => setOpen(open === play.id ? null : play.id)}
            />
          ))}
        </div>
      </div>
      <Scoreboard play={STILL[0]} />
    </div>
  )
}

function StillCard({
  play,
  slot,
  open,
  onToggle,
}: {
  play: DemoPlay
  slot: number
  open: boolean
  onToggle: () => void
}) {
  // Dropped in turn, newest last: the lanes alternate back from NOW.
  const vars = slotVars(
    slot,
    laneOf(STILL.length - slot),
  ) as React.CSSProperties
  return (
    <>
      <span aria-hidden="true" className="hs-shadow is-still" style={vars} />
      <button
        type="button"
        aria-pressed={open}
        data-landed=""
        data-front={slot === 0 ? '' : undefined}
        className="hs-card is-still"
        style={vars}
        onClick={onToggle}
      >
        <PlayFaces play={play} />
      </button>
    </>
  )
}
