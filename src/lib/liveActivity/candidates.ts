/**
 * From the owner's facts (live Games with their Stakes, Fantasy Matchups
 * with their Starters' Games) to ranked Live Activity candidates with
 * their cards (docs/adr/0014). Pure: ./inputs reads the facts from D1,
 * and LiveGame's signals patch a Game's score and clock between reads.
 */

import { fantasyCard, gameCard, isClutch } from './format'
import { fantasyKey, fantasyRank, gameKey, gameRank } from './focus'
import type {
  FantasyFacts,
  GameFacts,
  GameStakeLines,
  PlayLine,
} from './format'
import type { Candidate, FocusKey, GameStakeFacts } from './focus'
import type { ActivitySettings } from './engine'

export interface GameEntry {
  facts: GameFacts
  stake: Omit<GameStakeFacts, 'clutch'>
  lines: GameStakeLines
}

export interface FantasyEntry {
  facts: FantasyFacts
}

export interface Facts {
  /** When read (ms). */
  at: number
  games: Array<GameEntry>
  fantasy: Array<FantasyEntry>
}

export const EMPTY_FACTS: Facts = { at: 0, games: [], fantasy: [] }

/** What a LiveGame tells the activity after a poll that changed something. */
export interface GameSignal {
  gameId: string
  status: string
  score: { away: number; home: number }
  segmentLabel: string | null
  play: PlayLine | null
}

/** A Game's facts with a signal's newer score and clock. */
export function applySignal(facts: Facts, signal: GameSignal): Facts {
  return {
    ...facts,
    games: facts.games.map((g) =>
      g.facts.id === signal.gameId
        ? {
            ...g,
            facts: {
              ...g.facts,
              status: signal.status,
              score: signal.score,
              segmentLabel: signal.segmentLabel ?? g.facts.segmentLabel,
            },
          }
        : g,
    ),
  }
}

/** A Fantasy Matchup is on while Starters play, or between their Games. */
export function fantasyOn(f: FantasyFacts): boolean {
  const { inPlay, toGo, done } = f.starters
  return inPlay > 0 || (done > 0 && toGo > 0)
}

const isLive = (status: string) => status === 'live' || status === 'delayed'

export function buildCandidates(
  facts: Facts,
  plays: Readonly<Record<string, PlayLine>>,
  settings: ActivitySettings,
  focus: FocusKey | null,
  now: number,
): Array<Candidate> {
  const out: Array<Candidate> = []
  for (const g of facts.games) {
    const key = gameKey(g.facts.id)
    const pinned = settings.pinnedGameId === g.facts.id
    // A finished Game only stays a candidate as the focus, to show its Final.
    if (
      !isLive(g.facts.status) &&
      !(g.facts.status === 'final' && key === focus)
    )
      continue
    const clutch = isClutch(
      g.facts.league,
      g.facts.status,
      g.facts.segmentLabel,
      g.facts.score,
    )
    const rank = gameRank({ ...g.stake, clutch })
    if (rank === null && !pinned && key !== focus) continue
    out.push({
      key,
      rank: rank ?? 0,
      card: gameCard(
        g.facts,
        g.lines,
        plays[g.facts.id] ?? null,
        settings.style,
        now,
      ),
    })
  }
  for (const f of facts.fantasy) {
    const key = fantasyKey(f.facts.leagueRowId)
    const over = f.facts.starters.inPlay === 0 && f.facts.starters.toGo === 0
    if (!fantasyOn(f.facts) && !(over && key === focus)) continue
    out.push({
      key,
      rank: fantasyRank(f.facts.starters.inPlay),
      card: fantasyCard(f.facts, settings.style),
    })
  }
  return out
}
