/** Hand-written Games, Legs and Matchups for the Outlook's tests. */

import type { LineupPlayer, MatchupView } from '@/lib/fantasy/matchup'
import type { PredictionView } from '@/lib/kalshi/read'
import type { GameSummary } from '@/lib/model/timeline'
import type { GameBox, League } from '@/lib/model/types'
import type { OutlookInput } from '@/lib/outlook/outlook'
import { progressOf, targetOf } from '@/lib/kalshi/props'

export const DAY = '2026-12-05'
/** 9:24 PM Eastern on DAY. */
export const NOW = new Date('2026-12-06T02:24:00Z')
export const ago = (minutes: number) =>
  new Date(NOW.getTime() - minutes * 60_000).toISOString()

const TEAMS: Record<string, string> = {
  BOS: 'Boston Celtics',
  NYK: 'New York Knicks',
  MIN: 'Minnesota Timberwolves',
  DEN: 'Denver Nuggets',
  LAL: 'Los Angeles Lakers',
  LAC: 'LA Clippers',
  KC: 'Kansas City Chiefs',
  BUF: 'Buffalo Bills',
  NYY: 'New York Yankees',
  RED: 'Boston Red Sox',
  DUKE: 'Duke Blue Devils',
  UNC: 'North Carolina Tar Heels',
}
const team = (abbreviation: string) => ({
  id: `tm_${abbreviation}`,
  abbreviation,
  name: TEAMS[abbreviation],
  logoUrl: null,
})

export function game(
  away: string,
  home: string,
  score: [number, number],
  over: Partial<GameSummary> = {},
): GameSummary {
  return {
    id: `gm_${away}_${home}`,
    league: 'nba',
    sportsDay: DAY,
    status: 'live',
    startsAt: `${DAY}T23:30:00Z`,
    awayTeam: team(away),
    homeTeam: team(home),
    score: { away: score[0], home: score[1] },
    situation: null,
    ...over,
  }
}

type Rows = Array<[id: string, values: Array<string | number>, sub?: boolean]>
/** A box with one table a side. */
export function box(
  title: string,
  columns: Array<string>,
  away: Rows,
  home: Rows = [],
): GameBox {
  const table = (side: 'away' | 'home', rows: Rows) => ({
    side,
    title: `${side === 'away' ? 'AWY' : 'HOM'} ${title}`,
    columns,
    rows: rows.map(([id, values, sub = false]) => ({
      player: { id, name: id },
      note: null,
      sub,
      values,
    })),
  })
  return {
    linescore: {
      segments: [],
      away: [],
      home: [],
      totalColumns: [],
      awayTotals: [],
      homeTotals: [],
    },
    tables: [table('away', away), table('home', home)],
  }
}
/** A basketball box: minutes, points, rebounds, assists. */
export const hoops = (
  away: Record<string, [min: number, pts: number, reb?: number, ast?: number]>,
  home: typeof away = {},
) => {
  const rows = (side: typeof away): Rows =>
    Object.entries(side).map(([id, [m, p, r = 0, a = 0]]) => [
      id,
      [String(m), p, r, a],
    ])
  return box('Players', ['MIN', 'PTS', 'REB', 'AST'], rows(away), rows(home))
}

const PREFIX: Record<League, string> = {
  nba: 'KXNBA',
  nfl: 'KXNFL',
  mlb: 'KXMLB',
  nhl: 'KXNHL',
  cfb: 'KXNCAAF',
  cbb: 'KXNCAAMB',
}

export interface LegIn {
  /** "PTS", "SPREAD", "GAME": what follows the League in Kalshi's series. */
  market: string
  game: GameSummary | null
  box?: GameBox | null
  /** The market's strike: 29.5 for 30+. */
  strike?: number
  no?: boolean
  player?: string
  name?: string
  team?: string
  title?: string
  over?: Partial<PredictionView['legs'][number]>
}
export type Leg = PredictionView['legs'][number]

/** A Leg as readPredictions gives it, its Progress by the real rule. */
export function leg(l: LegIn): Leg {
  const sport = l.game?.league ?? 'nba'
  const eventTicker = `${PREFIX[sport]}${l.market}-26DEC05${l.game?.id ?? ''}`
  const teamId = l.team ? `tm_${l.team}` : null
  const title =
    l.title ??
    (l.player
      ? `${l.name ?? l.player}: ${targetOf(l.strike ?? null, '') ?? ''}+`
      : l.market)
  return {
    title,
    side: l.no ? 'no' : 'yes',
    eventTicker,
    chance: 0.41,
    status: 'pending',
    game: l.game,
    playerId: l.player ?? null,
    playerName: l.player ? (l.name ?? l.player) : null,
    teamId,
    progress: l.game
      ? progressOf({
          league: sport,
          eventTicker,
          title,
          floorStrike: l.strike ?? null,
          game: l.game,
          box: l.box ?? null,
          teamId,
          playerId: l.player ?? null,
        })
      : null,
    ...l.over,
  }
}

export function prediction(
  id: string,
  legs: Array<Leg>,
  over: Partial<PredictionView> = {},
): PredictionView {
  return {
    id,
    kind: legs.length > 1 ? 'combo' : 'single',
    side: 'yes',
    title: legs.map((l) => l.title).join(' · '),
    contracts: 40,
    cost: 18,
    status: 'open',
    result: null,
    payout: null,
    pnl: null,
    openedAt: `${DAY}T12:00:00Z`,
    settledAt: null,
    chance: 0.41,
    pricedAt: ago(1),
    entryChance: 0.45,
    value: 16.4,
    maxPayout: 40,
    history: [],
    legs,
    ...over,
  }
}

export function starter(
  playerId: string,
  teamAbbr: string,
  over: Partial<LineupPlayer> = {},
): LineupPlayer {
  return {
    espnId: playerId.length,
    playerId,
    name: playerId,
    slot: 'UTIL',
    slotId: 11,
    positionId: 1,
    starter: true,
    points: 10,
    projected: null,
    proTeamId: 1,
    injury: null,
    breakdown: [],
    teamId: `tm_${teamAbbr}`,
    ...over,
  }
}

export function league(
  id: string,
  mine: Array<LineupPlayer>,
  theirs: Array<LineupPlayer> | null,
  over: Partial<MatchupView> = {},
  scores: [number, number] = [944.5, 958],
): OutlookInput['leagues'][number] {
  const side = (
    name: string,
    lineup: Array<LineupPlayer>,
    score: number,
  ): MatchupView['mine'] => ({
    teamId: 1,
    name,
    abbrev: name,
    logo: null,
    record: null,
    score,
    projected: null,
    lineup,
  })
  return {
    id,
    name: id,
    enabled: true,
    updatedAt: ago(1),
    matchup: {
      sport: 'basketball',
      leagueName: id,
      scoringType: 'H2H_POINTS',
      matchupPeriod: 1,
      scoringPeriod: 1,
      mine: side('Mine', mine, scores[0]),
      opponent: theirs && side('Luka at Me Now', theirs, scores[1]),
      asOf: ago(1),
      ...over,
    },
  }
}

export const category = (
  statId: number,
  label: string,
  mine: number,
  opponent: number,
  reverse = false,
): NonNullable<MatchupView['categories']>[number] => ({
  statId,
  label,
  reverse,
  mine: String(mine),
  opponent: String(opponent),
  mineValue: mine,
  opponentValue: opponent,
  leader:
    mine === opponent
      ? 'tie'
      : mine > opponent !== reverse
        ? 'mine'
        : 'opponent',
})

export function input(
  over: Partial<Omit<OutlookInput, 'boxes'>> & {
    boxes?: Record<string, GameBox>
  },
): OutlookInput {
  const { boxes = {}, ...rest } = over
  return {
    now: NOW,
    games: [],
    changedAt: new Map(),
    headshots: new Map(),
    predictions: [],
    leagues: [],
    ...rest,
    boxes: new Map(Object.entries(boxes)),
  }
}
