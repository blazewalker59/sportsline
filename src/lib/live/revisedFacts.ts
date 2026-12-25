/**
 * What a Revision changed, of the facts that matter to someone reading the
 * Timeline (CONTEXT.md, "Revision"): the points, the result, the yards, or
 * who made the play. Sources revise nearly every Play (tacklers and assists
 * added, wording, the clock), so clients mark only these. Pure.
 */

import type { League, RevisedFact, SourceItem } from '@/lib/model/types'

/**
 * A Play's facts as first reported. A fact the Source hasn't given yet is
 * absent: filling it in later isn't a change.
 */
export interface KeyFacts {
  points?: number
  result?: string
  yards?: number
  /** Who made the play, by role (Source ids). */
  makers: Record<string, Array<string>>
}

/** Roles that make a play. Tacklers, assists, fielders and goalies don't. */
const MAKER_ROLES = new Set([
  'batter',
  'passer',
  'rusher',
  'receiver',
  'kicker',
  'punter',
  'returner',
  'recoverer',
  'sackedBy',
  'penalized',
  'scorer',
  'shooter',
  'blocker',
  'rebounder',
  'steal',
  'hitter',
  'winner',
  'player',
])

const isFootball = (league: League) => league === 'nfl' || league === 'cfb'
const isBasketball = (league: League) => league === 'nba' || league === 'cbb'

/**
 * What kind of play it was. Basketball's shot names ("Driving Layup Shot",
 * "Layup Shot") and football's returns ("Punt", "Punt Return") are the same
 * play worded another way.
 */
function resultOf(
  league: League,
  playType: string,
  description: string,
): string | undefined {
  const type = playType.toLowerCase().replace(/\s+/g, ' ').trim()
  if (!type || type === 'unknown') return undefined
  if (isFootball(league))
    return /^(punt|kickoff)( return)?( \((offense|defense)\))?$/.test(type)
      ? type.split(' ')[0]
      : type
  if (!isBasketball(league)) return type
  if (/turnover|traveling/.test(type)) return 'turnover'
  if (/free ?throw|shot|layup|dunk|jumper|hook|finger roll/.test(type)) {
    const made = /\bmisses\b|\bmissed\b|\bblocks\b/i.test(description)
      ? 'missed'
      : 'made'
    return `${made} ${/free ?throw/.test(type) ? 'free throw' : 'shot'}`
  }
  if (type.includes('foul') || type.includes('charge')) return 'foul'
  return type
}

/** Every Play's facts, by key, from all a Source reports of the Game. */
export function keyFacts(
  league: League,
  items: ReadonlyArray<SourceItem>,
): Map<string, KeyFacts> {
  const facts = new Map<string, KeyFacts>()
  let total = 0
  for (const item of [...items].sort((a, b) => a.sequence - b.sequence)) {
    // The running score moves when an earlier Play's does: only what this
    // one added is its own.
    const now = item.score.away + item.score.home
    const added = now - total
    total = now
    if (item.kind !== 'play') continue
    const detail =
      item.detail && typeof item.detail === 'object' ? item.detail : {}
    const { yards } = detail as { yards?: unknown }
    const result = resultOf(league, item.playType, item.description)
    const makers: KeyFacts['makers'] = {}
    const batted = item.involved.some((p) => p.role === 'batter')
    for (const p of item.involved)
      // A runner makes a stolen base, not the hit that moved them.
      if (MAKER_ROLES.has(p.role) || (p.role === 'runner' && !batted))
        (makers[p.role] ??= []).push(p.sourceId)
    facts.set(item.key, {
      ...(added > 0
        ? // The try after a touchdown is credited on the touchdown's row.
          { points: isFootball(league) && added >= 6 ? 6 : added }
        : {}),
      ...(result ? { result } : {}),
      ...(isFootball(league) && typeof yards === 'number' ? { yards } : {}),
      makers,
    })
  }
  return facts
}

/** Someone who made the play no longer did, and someone else did. */
function anotherMaker(was: KeyFacts['makers'], now: KeyFacts['makers']) {
  return Object.entries(was).some(([role, ids]) => {
    const current = now[role]
    return (
      current !== undefined &&
      ids.some((id) => !current.includes(id)) &&
      current.some((id) => !ids.includes(id))
    )
  })
}

/** What differs from the facts as first reported. */
export function revisedFacts(was: KeyFacts, now: KeyFacts): Array<RevisedFact> {
  const differs = <T>(a: T | undefined, b: T | undefined) =>
    a !== undefined && b !== undefined && a !== b
  return [
    ...(differs(was.points, now.points) ? (['score'] as const) : []),
    ...(differs(was.result, now.result) ? (['result'] as const) : []),
    ...(differs(was.yards, now.yards) ? (['yards'] as const) : []),
    ...(anotherMaker(was.makers, now.makers) ? (['players'] as const) : []),
  ]
}

/** The facts as first reported, with any the Source has given since. */
export function firstFacts(was: KeyFacts | undefined, now: KeyFacts): KeyFacts {
  return was
    ? { ...now, ...was, makers: { ...now.makers, ...was.makers } }
    : now
}
