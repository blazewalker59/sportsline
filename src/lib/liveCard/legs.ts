/**
 * A Prediction's Legs and the Viewer's own Starters as a card shows them
 * (docs/api-v1.md, "The Live Activity"): short names, a count against its
 * target, and where each stands. Pure.
 */

import { cut } from './words'
import type { CardLeg, CardStake, CardStarter } from './schema'
import type { GameSummary } from '@/lib/model/timeline'
import type { GameBox, League } from '@/lib/model/types'
import { legState } from '@/lib/kalshi/legState'
import { progressOf, statOf, targetOf } from '@/lib/kalshi/props'

export const MAX_LEGS = 5
export const MAX_STARTERS = 3
/** "first touchdown scorer" */
const STAT = 22

// ─── Names ────────────────────────────────────────────────────────────────

const SUFFIX = /^(?:jr|sr|ii|iii|iv|v)\.?$/i
/** Words that belong to the name after them: "St. Brown", "Van Noy". */
const PARTICLE = /^(?:st\.?|van|von|de|del|della|der|den|da|di|la|le|el)$/i

export function lastName(name: string): string {
  const words = name.trim().split(/\s+/)
  while (words.length > 1 && SUFFIX.test(words[words.length - 1])) words.pop()
  let from = words.length - 1
  while (from > 1 && PARTICLE.test(words[from - 1])) from--
  return words.slice(from).join(' ')
}

/** Last names, with the initial only where two different people share one. */
export function shortNames(names: ReadonlyArray<string>): Array<string> {
  const people = [...new Set(names)]
  return names.map((name) => {
    const last = lastName(name)
    const shared = people.some((n) => n !== name && lastName(n) === last)
    return cut(shared && name[0] ? `${name[0]}. ${last}` : last, 20)
  })
}

/** Nicknames of two words; every other is the last. */
const TWO_WORDS =
  /(?:Red Sox|White Sox|Blue Jays|Blue Jackets|Red Wings|Golden Knights|Maple Leafs)$/

export function teamName(
  league: League,
  team: { name: string; abbreviation: string },
): string {
  // A college's nickname isn't what it's known by.
  if (league === 'cfb' || league === 'cbb') return cut(team.abbreviation, 20)
  return cut(
    TWO_WORDS.exec(team.name)?.[0] ??
      team.name.split(' ').at(-1) ??
      team.abbreviation,
    20,
  )
}

// ─── Legs ─────────────────────────────────────────────────────────────────

export interface LegIn {
  title: string
  side: 'yes' | 'no'
  eventTicker: string
  playerId: string | null
  playerName: string | null
  teamId: string | null
  market: {
    status: string | null
    result: string | null
    floorStrike: number | null
    /** The YES chance now, 0–1. */
    yesChance: number | null
  } | null
  game: {
    id: string
    league: League
    status: string
    score: GameSummary['score']
    awayTeam: { id: string; name: string; abbreviation: string }
    homeTeam: { id: string; name: string; abbreviation: string }
    box: GameBox | null
  } | null
}

export const settled = (result: string | null | undefined) =>
  result === 'yes' || result === 'no'

export const percent = (chance: number) =>
  Math.min(100, Math.max(0, Math.round(chance * 100)))

/**
 * Did this Player play, as a Final's box score has it? One who never did may
 * be refunded, so only Kalshi can say how that Leg ends. Being in it isn't
 * enough where it says how long they played, nor is being in another table
 * where each kind of Player has their own.
 */
export function played(
  league: League,
  box: GameBox,
  playerId: string,
  table: string | undefined,
): boolean {
  const football = league === 'nfl' || league === 'cfb'
  return box.tables.some((t) => {
    if (!football && !t.title.endsWith(` ${table}`)) return false
    const row = t.rows.find((r) => r.player.id === playerId)
    if (!row) return false
    const time = t.columns.findIndex((c) => c === 'MIN' || c === 'TOI')
    return time < 0 || /[1-9]/.test(String(row.values.at(time) ?? ''))
  })
}

/** One Leg, but for its name, which depends on the others'. */
function legOf(leg: LegIn): { who: string; player: boolean; row: CardLeg } {
  const { game, market } = leg
  const stat = game && statOf(game.league, leg.eventTicker)
  const target = targetOf(market?.floorStrike ?? null, leg.title)
  const team =
    game && leg.teamId === game.homeTeam.id
      ? game.homeTeam
      : game && leg.teamId === game.awayTeam.id
        ? game.awayTeam
        : null
  const started = game && !['scheduled', 'postponed'].includes(game.status)
  const progress =
    game && started && (game.box || stat?.score)
      ? progressOf({
          ...leg,
          ...game,
          game,
          floorStrike: market?.floorStrike ?? null,
        })
      : null
  const now = progress && Math.trunc(progress.current)
  const spread = stat?.score === 'margin'
  const no = leg.side === 'no'
  // "Dan Adler: 20+ points", "Boston wins", "1st inning: Over 0.5 runs".
  const [before, after] = leg.title.split(/:\s*(.*)/s)
  const wins = /GAME$/.test(leg.eventTicker.split('-')[0])

  const words = (): Pick<CardLeg, 'stat' | 'target'> => {
    if (wins) return { stat: no ? 'not to win' : 'win', target: null }
    if (!stat || target === null)
      return {
        stat: cut(`${no ? 'no ' : ''}${(after || '').toLowerCase()}`, STAT),
        target: null,
      }
    if (spread)
      return no
        ? { stat: `not by ${target}+`, target: null }
        : { stat: 'spread', target }
    if (!no) return { stat: cut(stat.label, STAT), target }
    const under = `under ${target} ${stat.label}`
    return {
      stat: cut(
        under.length > STAT
          ? `under ${target} ${stat.label.split(' ').at(-1)}`
          : under,
        STAT,
      ),
      target: null,
    }
  }

  const state = ((): CardLeg['state'] => {
    const settledAs = legState(leg.side, market?.result)
    if (settledAs === 'won') return 'hit'
    if (settledAs === 'lost') return 'missed'
    if (settledAs === 'between') return 'void'
    // A count only goes up, but for a correction: read afresh each time, so
    // one taken back opens the Leg again. A lead can always turn.
    if (stat && !spread && target !== null && now !== null && now >= target)
      return no ? 'missed' : 'hit'
    // Over, and short of it. Only to show: Kalshi's result, above, is what
    // settles a Leg, and may yet say otherwise.
    if (
      game?.status === 'final' &&
      game.box &&
      leg.playerId &&
      stat?.table &&
      !stat.team &&
      now !== null &&
      played(game.league, game.box, leg.playerId, stat.table)
    )
      return no ? 'hit' : 'missed'
    return market?.status && market.status !== 'active' ? 'paused' : 'open'
  })()

  const yes = market?.yesChance ?? null
  return {
    who:
      leg.playerName ??
      (stat?.score === 'total'
        ? 'Total'
        : team && !leg.playerId
          ? teamName(game!.league, team)
          : before.replace(/\s+(?:wins?\b.*|winner\??)$/i, '')),
    player: leg.playerName !== null,
    row: {
      name: '',
      ...words(),
      now,
      chance:
        state === 'open' && yes !== null ? percent(no ? 1 - yes : yes) : null,
      state,
    },
  }
}

/** Which Legs matter most when there isn't room for all. */
const LEG_RANK = { missed: 0, open: 1, paused: 2, hit: 3, void: 4 }

/** The contract revision that knows `void`. */
const VOID_REVISION = 4

/** A card's stakes as this phone's app can draw them. */
export function forRevision(
  stakes: ReadonlyArray<CardStake>,
  revision = 3,
): Array<CardStake> {
  if (revision >= VOID_REVISION) return [...stakes]
  return stakes.map((s) =>
    s.legs
      ? {
          ...s,
          legs: s.legs.map((l) =>
            l.state === 'void' ? { ...l, state: 'paused' as const } : l,
          ),
        }
      : s,
  )
}

export function cardLegs(
  legs: ReadonlyArray<LegIn>,
  gameId: string,
): { all: Array<CardLeg>; legs: Array<CardLeg>; moreLegs: number } {
  const read = legs.map(legOf)
  const people = shortNames(read.flatMap((l) => (l.player ? [l.who] : [])))
  let next = 0
  const all = read.map((l) => ({
    ...l.row,
    name: l.player ? people[next++] : cut(l.who, 20),
  }))
  const chosen = new Set(
    all
      .map((leg, i) => ({
        i,
        rank: LEG_RANK[leg.state],
        here: legs[i].game?.id === gameId,
      }))
      .sort(
        (a, b) =>
          a.rank - b.rank || Number(b.here) - Number(a.here) || a.i - b.i,
      )
      .slice(0, MAX_LEGS)
      .map((l) => l.i),
  )
  return {
    all,
    legs: all.filter((_, i) => chosen.has(i)),
    moreLegs: all.length - chosen.size,
  }
}

/** The same choice again, for a push that's too long. */
export function fewerLegs(
  legs: ReadonlyArray<CardLeg>,
  max: number,
): Array<CardLeg> {
  const chosen = new Set(
    legs
      .map((leg, i) => ({ i, rank: LEG_RANK[leg.state] }))
      .sort((a, b) => a.rank - b.rank || a.i - b.i)
      .slice(0, max)
      .map((l) => l.i),
  )
  return legs.filter((_, i) => chosen.has(i))
}

// ─── Starters ─────────────────────────────────────────────────────────────

/** A Player's row in one of the box score's tables, by column. */
type Row = Record<string, string>

function rowIn(box: GameBox, table: string, playerId: string): Row | null {
  for (const t of box.tables) {
    if (!t.title.endsWith(` ${table}`)) continue
    const row = t.rows.find((r) => r.player.id === playerId)
    if (row)
      return Object.fromEntries(
        t.columns.map((c, i) => [c, String(row.values.at(i) ?? '')]),
      )
  }
  return null
}

const count = (value: string | undefined) => {
  const n = Number((value ?? '').split(/[-/]/)[0])
  return Number.isFinite(n) ? n : 0
}

/** "2 PTS 4 REB": the first always, the rest only if there are any. */
const line = (first: string, ...rest: Array<[number, string]>) =>
  [first, ...rest.flatMap(([n, unit]) => (n > 0 ? [`${n} ${unit}`] : []))].join(
    ' ',
  )

/** What a Player has done, or null with nothing in the box score yet. */
export function statLine(
  league: League,
  box: GameBox,
  playerId: string,
): string | null {
  const row = (table: string) => rowIn(box, table, playerId)
  const text = ((): string | null => {
    if (league === 'nba' || league === 'cbb') {
      const r = row('Players')
      if (!r || (count(r.MIN) === 0 && count(r.PTS) === 0)) return null
      return line(
        `${count(r.PTS)} PTS`,
        [count(r.REB), 'REB'],
        [count(r.AST), 'AST'],
      )
    }
    if (league === 'mlb') {
      const p = row('Pitching')
      if (p && Number(p.IP) > 0)
        return line(`${p.IP} IP`, [count(p.K), 'K'], [count(p.ER), 'ER'])
      const b = row('Batting')
      if (!b || count(b.AB) + count(b.BB) === 0) return null
      return line(
        `${count(b.H)}-${count(b.AB)}`,
        [count(b.RBI), 'RBI'],
        [count(b.R), 'R'],
      )
    }
    if (league === 'nhl') {
      const goalie = row('Goalies')
      if (goalie) return `${count(goalie['SV-SA'])} SV`
      const s = row('Skaters')
      return (
        s && line(`${count(s.G)} G`, [count(s.A), 'A'], [count(s.SOG), 'SOG'])
      )
    }
    // Football: what they do most of.
    const passing = row('Passing')
    if (passing && count(passing['C/ATT']?.split('/')[1]) > 4)
      return line(
        `${passing.YDS} YDS`,
        [count(passing.TD), 'TD'],
        [count(passing.INT), 'INT'],
      )
    const rushing = row('Rushing')
    const receiving = row('Receiving')
    if (!rushing && !receiving)
      return passing && line(`${passing.YDS} YDS`, [count(passing.TD), 'TD'])
    const yards = (r: Row | null) => Number(r?.YDS) || 0
    const tds = count(rushing?.TD) + count(receiving?.TD)
    return receiving && yards(receiving) >= yards(rushing)
      ? line(`${count(receiving.REC)} REC ${yards(receiving)} YDS`, [tds, 'TD'])
      : line(`${count(rushing?.CAR)} CAR ${yards(rushing)} YDS`, [tds, 'TD'])
  })()
  return text && cut(text, 22)
}

export function cardStarters(
  lineup: ReadonlyArray<{
    playerId?: string | null
    name: string
    starter: boolean
    points: number | null
  }>,
  league: League,
  box: GameBox | null,
  byPoints: boolean,
): Array<CardStarter> {
  if (!box) return []
  const playing = lineup.flatMap((p) => {
    const text =
      p.starter && p.playerId ? statLine(league, box, p.playerId) : null
    return text ? [{ ...p, text }] : []
  })
  const names = shortNames(playing.map((p) => p.name))
  return playing.slice(0, MAX_STARTERS).map((p, i) => ({
    name: names[i],
    line: p.text,
    points: byPoints && p.points !== null ? cut(p.points.toFixed(1), 6) : null,
  }))
}
