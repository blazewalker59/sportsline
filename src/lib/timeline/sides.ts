/**
 * Which team each named player is on, and the short "who did what" line for
 * Scoring bubbles. A Play records only its acting team (`side`); a player's
 * team follows from their role (a tackler, fielder, goalie or "drawn by"
 * player is on the other side). Pure.
 */

import type {
  ItemFacts,
  TimelineItem,
  TimelinePlayer,
} from '@/lib/model/timeline'
import type { League, Side } from '@/lib/model/types'

/** Roles played by the side opposite the Play's acting team, per League. */
const OPPONENT_ROLES: Record<
  Exclude<League, 'nfl' | 'cfb'>,
  ReadonlySet<string>
> = {
  mlb: new Set(['pitcher', 'fielder']),
  // NHL records a blocked shot under the blocking team: there the shooter
  // is the opponent (see playerSide).
  nhl: new Set(['goalie', 'loser', 'hittee', 'drew penalty']),
  nba: new Set(['blocker', 'steal']),
  cbb: new Set(['blocker', 'steal']),
}

/** NFL roles played by the team that snapped (or kicked) the ball. */
const NFL_OFFENSE = new Set([
  'passer',
  'receiver',
  'rusher',
  'kicker',
  'punter',
  'holder',
  'snapper',
  'fumbler',
  'patPasser',
  'patScorer',
  'patRusher',
])

/** NFL roles played by the team on defense (or receiving the kick). */
const NFL_DEFENSE = new Set([
  'tackler',
  'assistedBy',
  'sackedBy',
  'sacker',
  'passDefender',
  'defender',
  'interceptor',
  'returner',
  'recoverer',
  'forcedBy',
  'blocker',
])

/**
 * NFL plays where the ball changes hands. The Source credits these to the
 * team that ends up with the ball, while the sentence (and the roles) are
 * written from the snapping or kicking team's side.
 */
const POSSESSION_CHANGE =
  /interception|fumble recovery \(opponent\)|fumble return|kickoff|punt|blocked/i

export function playerSide(
  item: TimelineItem,
  player: Pick<TimelinePlayer, 'role'>,
): Side | null {
  if (!item.side) return null
  const other: Side = item.side === 'home' ? 'away' : 'home'
  if (item.league === 'nfl' || item.league === 'cfb') {
    const flipped = POSSESSION_CHANGE.test(item.playType ?? '')
    const offense = flipped ? other : item.side
    const defense = flipped ? item.side : other
    // On a return, the snapping team makes the tackle.
    if (flipped && (player.role === 'tackler' || player.role === 'assistedBy'))
      return offense
    if (NFL_OFFENSE.has(player.role)) return offense
    if (NFL_DEFENSE.has(player.role)) return defense
    // A return touchdown's scorer is the returner; otherwise the offense.
    if (player.role === 'scorer') return flipped ? defense : offense
    return null
  }
  if (item.league === 'nhl' && item.playType === 'blocked-shot') {
    return player.role === 'shooter' ? other : item.side
  }
  return OPPONENT_ROLES[item.league].has(player.role) ? other : item.side
}

function lastName(name: string): string {
  const parts = name.trim().split(/\s+/)
  return parts.length > 1 ? parts.slice(1).join(' ') : name
}

function byRole(
  item: ItemFacts,
  ...roles: Array<string>
): Array<TimelinePlayer> {
  return item.players.filter((p) => roles.includes(p.role))
}

/** A Scoring Play's short "who did what" line, or null when there's no good one. */
export function scoringSummary(item: ItemFacts): string | null {
  const text = item.description
  const first = (...roles: Array<string>) => byRole(item, ...roles)[0]
  switch (item.league) {
    case 'nfl':
    case 'cfb': {
      const yards = text.match(/for (-?\d+) yards?/)?.[1]
      const passer = first('passer')
      const receiver = first('receiver')
      if (passer && receiver)
        return `${lastName(passer.name)} → ${lastName(receiver.name)}${yards ? ` · ${yards} yds` : ''}`
      const rusher = first('rusher')
      if (rusher)
        return `${lastName(rusher.name)}${yards ? ` · ${yards}-yd run` : ''}`
      const kicker = first('kicker')
      const fg = text.match(
        /(\d+) yard field goal|field goal attempt from (\d+) yards/,
      )
      const fgYards = fg?.[1] ?? fg?.[2]
      if (kicker && fgYards)
        return `${lastName(kicker.name)} · ${fgYards}-yd field goal`
      const returner = first('interceptor', 'returner')
      const returned = text.match(/return (\d+) yards?/)?.[1] ?? yards
      if (returner)
        return `${lastName(returner.name)}${returned ? ` · ${returned}-yd return` : ''}`
      return null
    }
    case 'mlb': {
      const batter = first('batter')
      const verb = text.match(
        /\b(homers|singles|doubles|triples|walks|out on a sacrifice fly|grounds out|flies out|lines out|pops out|reaches on [a-z ]+ error|is hit by pitch)\b/,
      )?.[1]
      // Runners who crossed the plate, from the Play's named players.
      const scored = item.players
        .filter((p) => text.includes(`${p.name} scores`))
        .map((p) => lastName(p.name))
      const lead = batter
        ? `${lastName(batter.name)}${verb ? ` ${verb.replace('out on a sacrifice fly', 'sac fly')}` : ''}`
        : null
      const runners = scored.filter(
        (n) => !batter || n !== lastName(batter.name),
      )
      if (!lead)
        return runners.length
          ? `${runners.join(', ')} ${runners.length > 1 ? 'score' : 'scores'}`
          : null
      return runners.length
        ? `${lead} · ${runners.join(', ')} ${runners.length > 1 ? 'score' : 'scores'}`
        : lead
    }
    case 'nhl': {
      const scorer = first('scorer')
      if (!scorer) return null
      const count = text.match(/\((\d+)\)/)?.[1]
      const assists = byRole(item, 'assist').map((p) => lastName(p.name))
      return `${lastName(scorer.name)}${count ? ` (${count})` : ''}${assists.length ? ` · ${assists.join(', ')}` : ' · unassisted'}`
    }
    case 'nba':
    case 'cbb': {
      const shooter = first('shooter', 'player')
      if (!shooter) return null
      const feet = text.match(/(\d+)-foot/)?.[1]
      const assist = first('assist')
      return `${lastName(shooter.name)}${feet ? ` · ${feet} ft` : ''}${assist ? ` · ast ${lastName(assist.name)}` : ''}`
    }
  }
}
