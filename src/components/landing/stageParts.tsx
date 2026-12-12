import type { DemoPlay } from './plays'
import { LEAGUE_LABELS } from '@/lib/model/leagues'

/** A dial marked out on the same plane as the impact effects. */
export function FloorSurface() {
  return (
    <span className="hs-surface" aria-hidden="true">
      <span className="hs-spot">
        <span />
        <i />
        <b />
      </span>
    </span>
  )
}

/** The overhead board changes on contact, not when a play starts falling. */
export function Scoreboard({ play }: { play: DemoPlay }) {
  return (
    <div className="hs-readout well rounded-card" aria-hidden="true">
      <div className="hs-scores" key={play.id}>
        <span>
          <i style={{ background: play.away.color }} />
          {play.away.abbr}
        </span>
        <b>{play.after[0]}</b>
        <small>
          {LEAGUE_LABELS[play.league]}
          <strong>{play.segment}</strong>
        </small>
        <b>{play.after[1]}</b>
        <span>
          {play.home.abbr}
          <i style={{ background: play.home.color }} />
        </span>
      </div>
    </div>
  )
}
