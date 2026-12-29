/**
 * The Outlook (CONTEXT.md): Game by live Game, what the Viewer's open
 * Predictions and Fantasy Matchups still need from it, and where the two
 * pull against each other. The one place this is worked out: the web, Mac
 * and iPhone draw these words as they come (docs/adr/0013). Pure.
 */

import {
  categoryLine,
  isPlaying,
  matchupValue,
  openCategories,
  pointsText,
  pullOf,
  scoreText,
} from './fantasy'
import { legStanding, legStat, legTitle, percentText } from './leg'
import type { z } from 'zod'
import type {
  outlookConflictSchema,
  outlookGameSchema,
  outlookLineSchema,
  outlookSchema,
} from '@/lib/api/schemas'
import type { LineupPlayer, MatchupView } from '@/lib/fantasy/matchup'
import type { FantasyLeagueView } from '@/lib/fantasy/read'
import type { PredictionView } from '@/lib/kalshi/read'
import type { GameSummary } from '@/lib/model/timeline'
import type { GameBox } from '@/lib/model/types'
import type { LegStanding, OutlookLeg } from './leg'
import { shortNames } from '@/lib/liveCard/legs'
import { sportsDayOf } from '@/lib/model/sportsDay'
import { compareStarts } from '@/lib/time/instant'
import { isLiveGame } from '@/lib/timeline/stakes'

export type Outlook = z.output<typeof outlookSchema>
export type OutlookGame = z.output<typeof outlookGameSchema>
export type OutlookLine = z.output<typeof outlookLineSchema>
export type OutlookConflict = z.output<typeof outlookConflictSchema>

export interface OutlookInput {
  now: Date
  /** Today's Games, and any other a Leg is on that's still going. */
  games: ReadonlyArray<GameSummary>
  /** When each live Game last changed. */
  changedAt: ReadonlyMap<string, string>
  /** Box scores of the Games with a Leg on a Player or a Team's stat. */
  boxes: ReadonlyMap<string, GameBox>
  predictions: ReadonlyArray<PredictionView>
  /** Players' faces, by their id. */
  headshots: ReadonlyMap<string, string>
  leagues: ReadonlyArray<
    Pick<FantasyLeagueView, 'id' | 'name' | 'enabled' | 'updatedAt' | 'matchup'>
  >
}

/** Prices and Matchups are read every minute or less while Games are on. */
const OLD_READ_MS = 5 * 60_000
/** Longer than any interval: a live Game this quiet has stopped arriving. */
const OLD_GAME_MS = 25 * 60_000
/** Of what's still to start, this many are listed. */
const NEXT = 5

type Side = 'mine' | 'opponent'
interface Starter {
  league: League
  side: Side
  player: LineupPlayer
}
interface League {
  id: string
  name: string
  matchup: MatchupView
  staleSince: string | null
  /** Its Lineups are today's: an older day's say nothing of these Games. */
  current: boolean
}
interface OpenLeg {
  key: string
  prediction: PredictionView
  leg: OutlookLeg
  standing: Extract<LegStanding, { state: 'open' }>
}

export function buildOutlook(input: OutlookInput): Outlook {
  const { now } = input
  const old = (at: string | null | undefined, ms: number) =>
    at && now.getTime() - Date.parse(at) >= ms ? at : null

  const leagues = input.leagues.flatMap((l): Array<League> => {
    if (!l.enabled || !l.matchup) return []
    const readAt = l.matchup.asOf ?? l.updatedAt
    return [
      {
        id: l.id,
        name: l.name,
        matchup: l.matchup,
        staleSince: old(readAt, OLD_READ_MS),
        // A football Lineup is the week's; the others are set by the day.
        current:
          l.matchup.sport === 'football' ||
          sportsDayOf(new Date(readAt)) === sportsDayOf(now),
      },
    ]
  })
  const starters = leagues.flatMap((league) =>
    (['mine', 'opponent'] as const).flatMap((side) =>
      (league.matchup[side]?.lineup ?? [])
        .filter(isPlaying)
        .map((player): Starter => ({ league, side, player })),
    ),
  )
  const predictions = input.predictions.flatMap((p) => openLegs(p, input.boxes))

  const live = [...input.games]
    .filter(isLiveGame)
    .sort(
      (a, b) => compareStarts(a.startsAt, b.startsAt) || (a.id < b.id ? -1 : 1),
    )
  const inGame = (g: GameSummary) => (s: Starter) =>
    s.player.teamId === g.awayTeam.id || s.player.teamId === g.homeTeam.id
  const onNow = starters.filter((s) => live.some((g) => inGame(g)(s)))
  const playing = (league: League, side: Side) =>
    onNow.filter((s) => s.league === league && s.side === side).length

  const games = live.flatMap((game): Array<OutlookGame> => {
    const legs = predictions.filter((l) => l.leg.game?.id === game.id)
    const here = onNow.filter((s) => s.league.current && inGame(game)(s))
    if (legs.length === 0 && here.length === 0) return []
    return [
      {
        gameId: game.id,
        ...gameOutlook(legs, here, {
          old,
          playing,
          headshots: input.headshots,
        }),
        staleSince:
          game.status === 'live'
            ? old(input.changedAt.get(game.id), OLD_GAME_MS)
            : null,
      },
    ]
  })

  const withLines = new Set(
    games.flatMap((g) => g.predictions.map((p) => p.id)),
  )
  const held = input.predictions
    .filter((p) => withLines.has(p.id))
    .map((p) => ({
      combo: p.kind === 'combo',
      stake: {
        kind: 'prediction' as const,
        id: p.id,
        // Two singles both called "Prediction" would say nothing.
        label:
          p.kind === 'combo' || p.legs.length !== 1
            ? kindOf(p)
            : legTitle(p.legs[0], shortNames([p.legs[0].playerName ?? ''])[0]),
        value: percentText(p.chance),
        staleSince: old(p.pricedAt, OLD_READ_MS),
      },
    }))
  return {
    asOf: now.toISOString(),
    stakes: [
      ...held.filter((s) => s.combo).map((s) => s.stake),
      ...leagues
        .filter((l) => onNow.some((s) => s.league === l))
        .map((l) => ({
          kind: 'matchup' as const,
          id: l.id,
          label: l.name,
          value: matchupValue(l.matchup),
          staleSince: l.staleSince,
        })),
      // Last: a single Prediction is one line of its Game's already.
      ...held.filter((s) => !s.combo).map((s) => s.stake),
    ],
    games,
    next: nextUp(input, predictions, starters),
  }
}

const kindOf = (p: Pick<PredictionView, 'kind'>) =>
  p.kind === 'combo' ? 'Combo' : 'Prediction'

const legKey = (leg: OutlookLeg) =>
  `${leg.eventTicker ?? ''}|${leg.title}|${leg.side}`

/**
 * An open Prediction's Legs still to be decided. None once a Leg is lost:
 * a Combo needs them all. None of a Combo held against (No): it wants any
 * one to fail, which isn't something to need of a Game.
 */
function openLegs(
  p: PredictionView,
  boxes: OutlookInput['boxes'],
): Array<OpenLeg> {
  if (p.status !== 'open' || (p.kind === 'combo' && p.side === 'no')) return []
  const read = p.legs.map((leg) => ({
    leg,
    standing: legStanding(leg, boxes.get(leg.game?.id ?? '') ?? null),
  }))
  if (read.some((l) => l.standing.state === 'dead')) return []
  return read.flatMap(({ leg, standing }) =>
    standing.state === 'open'
      ? [{ key: legKey(leg), prediction: p, leg, standing }]
      : [],
  )
}

/** "Your starter", "Opp. starter": each once, whatever the leagues. */
function starterNote(starters: ReadonlyArray<Starter>): string | null {
  const words = [
    starters.some((s) => s.side === 'mine') && 'Your starter',
    starters.some((s) => s.side === 'opponent') && 'Opp. starter',
  ].filter(Boolean)
  return words.length ? words.join(' · ') : null
}

const unique = <T>(xs: ReadonlyArray<T>) => [...new Set(xs)]

type Subject = OutlookLine['subject']
type Headshots = OutlookInput['headshots']

const subjectOf = (leg: OutlookLeg, headshots: Headshots): Subject => ({
  kind: leg.playerId ? 'player' : leg.teamId ? 'team' : 'game',
  playerId: leg.playerId,
  teamId: subjectTeam(leg),
  name: leg.playerId ? leg.playerName : null,
  headshotUrl: headshots.get(leg.playerId ?? '') ?? null,
})

const playerSubject = (p: LineupPlayer, headshots: Headshots): Subject => ({
  kind: 'player',
  playerId: p.playerId ?? null,
  teamId: p.teamId ?? null,
  name: p.name,
  headshotUrl: headshots.get(p.playerId ?? '') ?? p.headshot ?? null,
})

/** Whose mark it wears: betting against a Team is being for the other. */
function subjectTeam(leg: OutlookLeg): string | null {
  const g = leg.game
  if (!g || !leg.teamId || leg.playerId || leg.side === 'yes') return leg.teamId
  if (!/(?:GAME|SPREAD)$/.test((leg.eventTicker ?? '').split('-')[0]))
    return leg.teamId
  return leg.teamId === g.homeTeam.id ? g.awayTeam.id : g.homeTeam.id
}

function gameOutlook(
  legs: ReadonlyArray<OpenLeg>,
  here: ReadonlyArray<Starter>,
  {
    old,
    playing,
    headshots,
  }: {
    headshots: Headshots
    old: (at: string | null | undefined, ms: number) => string | null
    playing: (league: League, side: Side) => number
  },
): Omit<OutlookGame, 'gameId' | 'staleSince'> {
  // One set of short names for the Game, so two Browns are told apart.
  const people = unique([
    ...legs.flatMap((l) => l.leg.playerName ?? []),
    ...here.map((s) => s.player.name),
  ])
  const short = new Map(shortNames(people).map((n, i) => [people[i], n]))
  const nameOf = (full: string | null) =>
    full === null ? null : (short.get(full) ?? full)
  const startersOf = (leg: OutlookLeg) =>
    leg.playerId ? here.filter((s) => s.player.playerId === leg.playerId) : []

  // The same market in two Predictions is one need, on one line.
  const needs = [...new Set(legs.map((l) => l.key))].map((key) => {
    const same = legs.filter((l) => l.key === key)
    const { leg, standing } = same[0]
    const started = startersOf(leg)
    return {
      key,
      leg,
      standing,
      started,
      predictions: same.map((l) => l.prediction),
      against: started.filter((s) => pullsAgainst(leg, s)),
    }
  })
  const conflicts = needs.flatMap((n): Array<OutlookConflict> => {
    if (n.against.length === 0 || !n.leg.playerId) return []
    const [{ side, player, league }] = n.against
    return [
      {
        id: n.key,
        playerId: n.leg.playerId,
        name: n.leg.playerName ?? player.name,
        need: {
          label: 'You need',
          figure: n.standing.figure,
          detail: n.standing.detail,
        },
        starter: {
          side,
          label: side === 'mine' ? 'You get' : 'They get',
          value: starterValue(league.matchup, player),
          detail: league.matchup[side]?.name ?? '',
        },
        predictions: n.predictions.map((p) => ({
          id: p.id,
          title: p.kind === 'combo' ? predictionLabel(p) : p.title,
          cost: p.cost,
          chance: percentText(p.chance),
          pays: p.maxPayout ?? p.contracts,
        })),
        matchups: unique(n.against.map((s) => s.league)).map((l) => ({
          leagueId: l.id,
          name: l.name,
          mine: scoreText(l.matchup, l.matchup.mine.score),
          opponent:
            l.matchup.opponent &&
            scoreText(l.matchup, l.matchup.opponent.score),
          myPlaying: playing(l, 'mine'),
          theirPlaying: playing(l, 'opponent'),
        })),
      },
    ]
  })
  const conflictOf = (key: string) =>
    conflicts.some((c) => c.id === key) ? key : null

  const legLines = needs.map((n): OutlookLine => {
    const starts = starterNote(n.started)
    const kinds = unique(n.predictions.map(kindOf)).join(' · ')
    return {
      id: n.key,
      subject: subjectOf(n.leg, headshots),
      title: n.standing.figure
        ? ((n.leg.playerId && nameOf(n.leg.playerName)) ??
          legTitle(n.leg, null))
        : legTitle(n.leg, nameOf(n.leg.playerName)),
      note: starts
        ? `${kinds}${conflictOf(n.key) ? ' and ' : ' · '}${starts}`
        : kinds,
      figure: n.standing.figure,
      detail: n.standing.detail,
      conflict: conflictOf(n.key),
    }
  })
  const matchups = unique(here.map((s) => s.league)).map((l) => {
    const of = (side: Side) =>
      here.filter((s) => s.league === l && s.side === side).map((s) => s.player)
    const [mine, theirs] = [of('mine'), of('opponent')]
    const { matchup: m } = l
    const total = (ps: ReadonlyArray<LineupPlayer>, score: number) =>
      m.categories
        ? scoreText(m, score)
        : pointsText(ps.reduce((sum, p) => sum + (p.points ?? 0), 0))
    const rows = (ps: ReadonlyArray<LineupPlayer>) =>
      ps.map((p) => ({
        playerId: p.playerId ?? null,
        name: nameOf(p.name) ?? p.name,
        value: starterValue(m, p),
      }))
    return {
      open: openCategories(m, mine),
      row: {
        leagueId: l.id,
        name: l.name,
        scoring: m.categories ? ('categories' as const) : ('points' as const),
        mine: total(mine, m.mine.score),
        opponent: m.opponent && total(theirs, m.opponent.score),
        myStarters: rows(mine),
        theirStarters: rows(theirs),
        staleSince: l.staleSince,
      },
    }
  })
  const categoryLines = matchups.flatMap(
    ({ open, row }): Array<OutlookLine> => {
      // The nearest one only: the Game's own page has the rest.
      const c = open.at(0)
      if (!c) return []
      return [
        {
          id: `${row.leagueId}|${c.label}`,
          subject: playerSubject(c.player, headshots),
          title: nameOf(c.player.name) ?? c.player.name,
          note: `${row.name} · ${c.label} ${c.score}`,
          figure: c.figure,
          detail: c.detail,
          conflict: null,
        },
      ]
    },
  )

  // Conflicts, then Players, then the rest; otherwise as they were made, so
  // a line doesn't move because a count did.
  const rank = (l: OutlookLine) =>
    l.conflict ? 0 : l.subject.kind === 'player' ? 1 : 2
  return {
    lines: [
      ...legLines
        .map((l, i) => ({ l, i }))
        .sort((a, b) => rank(a.l) - rank(b.l) || a.i - b.i)
        .map(({ l }) => l),
      ...categoryLines,
    ],
    predictions: unique(legs.map((l) => l.prediction)).map((p) => ({
      id: p.id,
      label: predictionLabel(p),
      title: p.title,
      chance: percentText(p.chance),
      pays: p.maxPayout ?? p.contracts,
      staleSince: old(p.pricedAt, OLD_READ_MS),
      legs: legs
        .filter((l) => l.prediction === p)
        .map(({ key, leg, standing }) => ({
          id: key,
          subject: subjectOf(leg, headshots),
          title: legTitle(leg, nameOf(leg.playerName)),
          note: starterNote(startersOf(leg)),
          figure: standing.figure,
          detail: standing.detail,
          share: standing.share,
          conflict: conflictOf(key),
        })),
    })),
    matchups: matchups.map(({ open, row }) => ({
      ...row,
      categories: open.map(({ player: _, ...c }) => c),
    })),
    conflicts,
  }
}

const predictionLabel = (p: PredictionView) =>
  p.kind === 'combo' ? `Combo · ${p.legs.length} legs` : 'Prediction'

const starterValue = (m: MatchupView, p: LineupPlayer) =>
  m.categories ? categoryLine(p) : pointsText(p.points ?? 0)

/** What the Leg wants of the Player costs the Viewer in this Matchup. */
function pullsAgainst(leg: OutlookLeg, s: Starter): boolean {
  const stat = legStat(leg)
  if (stat === null) return false
  const wants = leg.side === 'yes' ? 1 : -1
  const theirs = s.side === 'mine' ? 1 : -1
  return wants * theirs * pullOf(s.league.matchup, stat) < 0
}

/** What starts later today: open Legs, and the Viewer's own Starters. */
function nextUp(
  { games, headshots }: OutlookInput,
  legs: ReadonlyArray<OpenLeg>,
  starters: ReadonlyArray<Starter>,
): Outlook['next'] {
  type Next = Outlook['next'][number]
  const mine = starters.filter((s) => s.side === 'mine' && s.league.current)
  const upcoming = games
    .filter((g) => g.status === 'scheduled')
    .sort((a, b) => compareStarts(a.startsAt, b.startsAt))
  const rows = upcoming.flatMap((g): Array<Next> => {
    const here = legs.filter((l) => l.leg.game?.id === g.id)
    const group = (l: OpenLeg) => l.leg.playerId ?? l.key
    const fromLegs = unique(here.map(group)).map((id): Next => {
      const same = here.filter((l) => group(l) === id)
      const { leg } = same[0]
      const starts = mine.some(
        (s) => leg.playerId && s.player.playerId === leg.playerId,
      )
      return {
        gameId: g.id,
        subject: subjectOf(leg, headshots),
        title: (leg.playerId && leg.playerName) || legTitle(leg, null),
        note: [
          ...unique(same.map((l) => kindOf(l.prediction))),
          ...(starts ? ['Your starter'] : []),
        ].join(' · '),
        startsAt: g.startsAt,
      }
    })
    const listed = new Set(here.map((l) => l.leg.playerId))
    const others = mine.flatMap(({ player: p }) =>
      (p.teamId === g.awayTeam.id || p.teamId === g.homeTeam.id) &&
      !listed.has(p.playerId ?? null)
        ? [p]
        : [],
    )
    const seen = new Set<string>()
    const fromLineups = others.flatMap((p): Array<Next> => {
      const id = p.playerId ?? p.name
      if (seen.has(id)) return []
      seen.add(id)
      return [
        {
          gameId: g.id,
          subject: playerSubject(p, headshots),
          title: p.name,
          note: 'Your starter',
          startsAt: g.startsAt,
        },
      ]
    })
    return [...fromLegs, ...fromLineups]
  })
  return rows.slice(0, NEXT)
}
