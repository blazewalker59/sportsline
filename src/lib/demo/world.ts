/**
 * The demo as it stands at a moment (docs/adr/0027): two Games always on,
 * one just over, two to come and last night's, whatever's really being
 * played. Everything follows from the time, so it moves by itself and can
 * be worked out again anywhere. Pure.
 */

import { PLAYERS, TEAMS, playersOf } from './cast'
import { basketball, boxOf, football, hockey, linesOf } from './play'
import type { DemoPlayer, TeamKey } from './cast'
import type { DemoPlay, Lines } from './play'
import type {
  fantasyLeagues,
  games,
  kalshiMarkets,
  kalshiPrices,
  timelineItems,
} from '@/lib/db/schema'
import type { MatchupView } from '@/lib/fantasy/matchup'
import { rostersOf } from '@/lib/fantasy/whoHas'
import { shiftSportsDay, sportsDayOf } from '@/lib/model/sportsDay'

const MINUTE = 60_000
/** The Games on now start again this often, from an hour in. */
const ROUND_MS = 180 * MINUTE
const ALREADY_IN = 60

type Row<T extends { $inferSelect: unknown }> = T['$inferSelect']
type LeagueRow = Pick<
  Row<typeof fantasyLeagues>,
  | 'leagueId'
  | 'sport'
  | 'provider'
  | 'season'
  | 'teamId'
  | 'name'
  | 'teamName'
  | 'standings'
  | 'leaders'
  | 'rosters'
> & { matchup: MatchupView }

export const GAME = {
  basketball: 'gm_demo_basketball',
  football: 'gm_demo_football',
  hockey: 'gm_demo_hockey',
  tonight: 'gm_demo_tonight',
  tomorrow: 'gm_demo_tomorrow',
  lastBasketball: 'gm_demo_last_basketball',
  lastFootball: 'gm_demo_last_football',
} as const

/** The markets held open; what's settled is in ./viewer. */
export const STAR = playersOf('HCH')[0]
export const RECEIVER = playersOf('LPL')[2]
export const MARKET = {
  herons: 'KXNBAGAME-DEMO-HCH',
  star: 'KXNBAPTS-DEMO-STAR25',
  lanterns: 'KXNFLGAME-DEMO-LPL',
  receiver: 'KXNFLRECYDS-DEMO-REC70',
  gulls: 'KXNFLGAME-DEMOTMW-CVG',
  anchors: 'KXNHLGAME-DEMO-IHA',
  owls: 'KXNBAGAME-DEMOLAST-NGO',
  drovers: 'KXNFLGAME-DEMOLAST-SPD',
} as const

export interface World {
  now: number
  sportsDay: string
  games: Array<Row<typeof games>>
  items: Array<Row<typeof timelineItems>>
  markets: Array<Row<typeof kalshiMarkets>>
  prices: Array<Row<typeof kalshiPrices>>
  leagues: Array<LeagueRow>
}

const iso = (ms: number) => new Date(ms).toISOString()
const round2 = (n: number) => Math.round(n * 100) / 100
const likely = (x: number) =>
  Math.min(0.97, Math.max(0.03, 1 / (1 + Math.exp(-x))))

/** Last night's Games, played from the first seed the home side wins by. */
function homeWin(
  play: (seed: number) => Array<DemoPlay>,
  from: number,
): Array<DemoPlay> {
  for (let seed = from; ; seed++) {
    const plays = play(seed)
    const last = plays[plays.length - 1]
    if (last.home > last.away) return plays
  }
}

export function demoWorld(now: number): World {
  const round = Math.floor(now / ROUND_MS)
  const minutesIn = ALREADY_IN + (now - round * ROUND_MS) / MINUTE
  const tipped = now - minutesIn * MINUTE
  const roundEnds = (round + 1) * ROUND_MS
  const sportsDay = sportsDayOf(new Date(now))
  const yesterday = shiftSportsDay(sportsDay, -1)
  const dayNumber = Date.parse(sportsDay) / 86_400_000
  // 7:30pm Eastern or so, the evening before.
  const lastNight = Date.parse(`${sportsDay}T00:30:00Z`)

  const hoops = basketball('RMC', 'HCH', round)
  const gridiron = football('GFB', 'LPL', round + 7)
  const lastHoops = homeWin((s) => basketball('CBF', 'NGO', s), dayNumber * 50)
  const lastGridiron = homeWin(
    (s) => football('CVG', 'SPD', s),
    dayNumber * 50 + 25,
  )
  const upTo = (plays: Array<DemoPlay>, minute: number) =>
    plays.filter((p) => p.at <= minute)

  const out: World = {
    now,
    sportsDay,
    games: [],
    items: [],
    markets: [],
    prices: [],
    leagues: [],
  }
  const add = (
    id: string,
    away: TeamKey,
    home: TeamKey,
    day: string,
    startsAt: number,
    plays: Array<DemoPlay> | null,
    run: string,
  ) => {
    const last = plays?.at(-1)
    const status = !last
      ? 'scheduled'
      : last.milestone === 'final'
        ? 'final'
        : 'live'
    const next = plays?.filter((p) => p.next).at(-1)?.next
    const { league } = TEAMS[away]
    out.games.push({
      id,
      league,
      sportsDay: day,
      startsAt: iso(startsAt),
      status,
      awayTeamId: TEAMS[away].id,
      homeTeamId: TEAMS[home].id,
      awayScore: last?.away ?? 0,
      homeScore: last?.home ?? 0,
      awayRank: null,
      homeRank: null,
      awayConference: null,
      homeConference: null,
      situation:
        status === 'live' && last
          ? {
              segmentLabel: last.segmentLabel,
              detail:
                league === 'nba'
                  ? {
                      onCourt: [away, home].flatMap((k) =>
                        playersOf(k)
                          .slice(0, 5)
                          .map((p) => p.id),
                      ),
                    }
                  : (next ?? {}),
            }
          : null,
      box: plays && boxOf(away, home, plays),
      updatedAt: iso(now),
    })
    plays?.forEach((p, sequence) => {
      out.items.push({
        id: `it_${id.slice(3)}_${run}_${sequence}`,
        gameId: id,
        itemKey: `${run}:${sequence}`,
        league,
        sportsDay: day,
        awayTeamId: TEAMS[away].id,
        homeTeamId: TEAMS[home].id,
        kind: p.milestone ? 'milestone' : 'play',
        side: p.side,
        sequence,
        occurredAt: iso(startsAt + p.at * MINUTE),
        segmentLabel: p.segmentLabel,
        awayScore: p.away,
        homeScore: p.home,
        description: p.description,
        playType: p.type,
        significance: p.significance,
        milestone: p.milestone,
        status: 'active',
        revisedAt: null,
        revisedFacts: null,
        overturnOf: null,
        players: p.players,
        detail: p.detail,
      })
    })
  }
  // A Game keeps its items for a round and a Sports Day.
  const run = `${round}_${dayNumber}`
  const live = {
    hoops: upTo(hoops, minutesIn),
    gridiron: upTo(gridiron, minutesIn),
  }
  add(
    GAME.lastBasketball,
    'CBF',
    'NGO',
    yesterday,
    lastNight,
    lastHoops,
    String(dayNumber),
  )
  add(
    GAME.lastFootball,
    'CVG',
    'SPD',
    yesterday,
    lastNight - 40 * MINUTE,
    lastGridiron,
    String(dayNumber),
  )
  add(
    GAME.hockey,
    'KLL',
    'IHA',
    sportsDay,
    round * ROUND_MS - 330 * MINUTE,
    hockey(),
    run,
  )
  add(GAME.football, 'GFB', 'LPL', sportsDay, tipped, live.gridiron, run)
  add(GAME.basketball, 'RMC', 'HCH', sportsDay, tipped, live.hoops, run)
  add(GAME.tonight, 'NGO', 'CBF', sportsDay, roundEnds + 60 * MINUTE, null, run)
  add(
    GAME.tomorrow,
    'SPD',
    'CVG',
    shiftSportsDay(sportsDay, 1),
    roundEnds + 22 * 60 * MINUTE,
    null,
    run,
  )

  // ─── Odds: from the score, the time left and what a Player has so far ───
  const chances = (minute: number): Record<string, number> => {
    const left = Math.sqrt(Math.max(1, GAME_LEFT - minute))
    const lead = (plays: Array<DemoPlay>) => {
      const last = upTo(plays, minute).at(-1)
      return last ? last.home - last.away : 0
    }
    const pace = (
      plays: Array<DemoPlay>,
      p: DemoPlayer,
      stat: string,
      target: number,
      usual: number,
    ) => {
      const has = linesOf(upTo(plays, minute)).get(p.id)?.[stat] ?? 0
      if (has >= target) return 0.99
      const more = (usual * Math.max(0, GAME_LEFT - minute)) / GAME_LEFT
      return likely((has + more - target) / (0.03 * usual * left))
    }
    return {
      [MARKET.herons]: likely(0.2 + (lead(hoops) * 2) / left),
      [MARKET.star]: pace(hoops, STAR, 'PTS', 25, 25),
      [MARKET.lanterns]: likely(0.1 + (lead(gridiron) * 2.4) / left),
      [MARKET.receiver]: pace(gridiron, RECEIVER, 'RECYDS', 70, 75),
      [MARKET.gulls]: 0.44 + 0.02 * Math.sin(minute / 40),
    }
  }
  const market = (
    ticker: string,
    title: string,
    chance: number,
    over: Partial<Row<typeof kalshiMarkets>> = {},
  ) =>
    out.markets.push({
      ticker,
      eventTicker: ticker.split('-').slice(0, 2).join('-'),
      title,
      yesBid: round2(Math.max(0.01, chance - 0.01)),
      yesAsk: round2(Math.min(0.99, chance + 0.01)),
      lastPrice: round2(chance),
      floorStrike: null,
      status: 'active',
      result: null,
      settlementValue: null,
      updatedAt: iso(now),
      ...over,
    })
  const settled = {
    status: 'finalized',
    result: 'yes',
    settlementValue: 1,
  }
  const at = chances(minutesIn)
  market(MARKET.herons, 'Harbor City wins', at[MARKET.herons])
  market(MARKET.star, `${STAR.name}: 25+ points`, at[MARKET.star], {
    floorStrike: 24.5,
  })
  market(MARKET.lanterns, 'Lakeport wins', at[MARKET.lanterns])
  market(
    MARKET.receiver,
    `${RECEIVER.name}: 70+ receiving yards`,
    at[MARKET.receiver],
    { floorStrike: 69.5 },
  )
  market(MARKET.gulls, 'Cape Verity wins', at[MARKET.gulls])
  market(MARKET.anchors, 'Iron Harbor wins', 1, settled)
  market(MARKET.owls, 'Northgate wins', 1, settled)
  market(MARKET.drovers, 'Silver Plains wins', 1, settled)
  // A point every ten minutes, from four hours back.
  const latest = Math.floor(now / (10 * MINUTE)) * 10 * MINUTE
  for (let t = latest - 240 * MINUTE; t <= latest; t += 10 * MINUTE)
    for (const [ticker, chance] of Object.entries(
      chances((t - tipped) / MINUTE),
    ))
      out.prices.push({ ticker, at: iso(t).slice(0, 16), chance })

  out.leagues = fantasy(
    now,
    linesOf([
      ...live.hoops,
      ...live.gridiron,
      ...lastGridiron,
      // Fantasy basketball counts the day's Games alone.
    ]),
  )
  return out
}

const GAME_LEFT = 250

// ─── Fantasy ───────────────────────────────────────────────────────────────

const SCORING = {
  basketball: [
    ['PTS', 'PTS', 1],
    ['REB', 'REB', 1.2],
    ['AST', 'AST', 1.5],
    ['STL', 'STL', 3],
    ['BLK', 'BLK', 3],
  ],
  football: [
    ['PASSYDS', 'Pass Yds', 0.04],
    ['PASSTD', 'Pass TD', 4],
    ['INT', 'INT', -2],
    ['RUSHYDS', 'Rush Yds', 0.1],
    ['RUSHTD', 'Rush TD', 6],
    ['REC', 'Rec', 0.5],
    ['RECYDS', 'Rec Yds', 0.1],
    ['RECTD', 'Rec TD', 6],
    ['FG', 'FG', 3],
    ['XP', 'XP', 1],
  ],
} as const
type Sport = keyof typeof SCORING

const SLOTS: Record<string, { slotId: number; positionId: number }> = {
  PG: { slotId: 0, positionId: 1 },
  SG: { slotId: 1, positionId: 2 },
  SF: { slotId: 2, positionId: 3 },
  PF: { slotId: 3, positionId: 4 },
  C: { slotId: 4, positionId: 5 },
  G: { slotId: 5, positionId: 1 },
  F: { slotId: 6, positionId: 3 },
  QB: { slotId: 0, positionId: 1 },
  RB: { slotId: 2, positionId: 2 },
  WR: { slotId: 4, positionId: 3 },
  TE: { slotId: 6, positionId: 4 },
  K: { slotId: 17, positionId: 5 },
}

/** Far past any real ESPN id, so none of them is a real person's. */
const FIRST_FANTASY_ID = 990_000_001

/** `HCH0` is Harbor City's first Player; a trailing `-` benches them. */
const ROSTERS: Record<Sport, { mine: string; opponent: string }> = {
  basketball: {
    mine: 'HCH0 RMC1 HCH2 CBF3 NGO4 RMC5- CBF6-',
    opponent: 'RMC0 HCH1 RMC2 HCH3 RMC4 NGO5- HCH6-',
  },
  football: {
    mine: 'LPL0 GFB1 LPL2 SPD3 LPL4 SPD5 CVG1- CVG2-',
    opponent: 'GFB0 LPL1 GFB2 CVG3 GFB4 LPL5 SPD1- LPL3-',
  },
}

function lineup(sport: Sport, roster: string, lines: Lines) {
  return roster.split(' ').map((spec) => {
    const key = spec.slice(0, 3) as TeamKey
    const p = playersOf(key)[Number(spec[3])]
    const starter = !spec.endsWith('-')
    const slot = SLOTS[p.position]
    const stats = lines.get(p.id)
    const breakdown = SCORING[sport].flatMap(([stat, label, worth], statId) =>
      stats?.[stat]
        ? [
            {
              statId,
              label,
              value: stats[stat],
              points: round2(stats[stat] * worth),
            },
          ]
        : [],
    )
    const index = PLAYERS.indexOf(p)
    return {
      espnId: FIRST_FANTASY_ID + index,
      headshot: null,
      playerId: p.id,
      name: p.name,
      slot: starter ? p.position : 'BE',
      slotId: starter ? slot.slotId : sport === 'football' ? 20 : 12,
      positionId: slot.positionId,
      starter,
      points: stats
        ? round2(breakdown.reduce((sum, b) => sum + b.points, 0))
        : null,
      projected:
        sport === 'football' ? 8 + ((index * 7) % 13) : 24 + ((index * 7) % 19),
      proTeamId: null,
      injury: null,
      breakdown,
      teamId: p.teamId,
      teamLogo: null,
      teamAbbrev: key,
    }
  })
}

const FANTASY_TEAMS = [
  ['Paper Lanterns', 'PAPR'],
  ['Corner Office', 'CRNR'],
  ['Nap Kings', 'NAPS'],
  ['Second Breakfast', 'BRKF'],
  ['Weekend Plans', 'WKND'],
  ['Loose Change', 'CHNG'],
] as const

function fantasy(now: number, lines: Lines): Array<LeagueRow> {
  return (['basketball', 'football'] as const).map((sport): LeagueRow => {
    const football_ = sport === 'football'
    const name = football_ ? 'Demo Sunday League' : 'Demo Hoops League'
    const scoringPeriod = football_ ? 17 : 70
    const matchupPeriod = football_ ? 17 : 10
    const record = (i: number) => `${11 - i * 2 + (i > 2 ? 1 : 0)}-${2 + i * 2}`
    const team = (i: number) => ({
      teamId: i + 1,
      name: FANTASY_TEAMS[i][0],
      abbrev: FANTASY_TEAMS[i][1],
      logo: null,
      record: record(i),
    })
    const side = (i: number, roster: string) => {
      const players = lineup(sport, roster, lines)
      const starters = players.filter((p) => p.starter)
      return {
        ...team(i),
        score: round2(starters.reduce((n, p) => n + (p.points ?? 0), 0)),
        projected: starters.reduce((n, p) => n + p.projected, 0),
        lineup: players,
      }
    }
    const mine = side(0, ROSTERS[sport].mine)
    const opponent = side(1, ROSTERS[sport].opponent)
    const scale = football_ ? 1 : 1.6
    const others = [
      { left: 2, right: 3 },
      { left: 4, right: 5 },
    ].map(({ left, right }) => ({
      left: { ...team(left), score: round2((60 + left * 9.3) * scale) },
      right: { ...team(right), score: round2((55 + right * 8.7) * scale) },
    }))
    const scores = [mine, opponent, ...others.flatMap((o) => [o.left, o.right])]
    return {
      leagueId: `demo-${sport}`,
      sport,
      provider: football_ ? 'sleeper' : 'espn',
      season: Number(sportsDayOf(new Date(now)).slice(0, 4)),
      teamId: 1,
      name,
      teamName: mine.name,
      matchup: {
        sport,
        leagueName: name,
        scoringType: 'H2H_POINTS',
        matchupPeriod,
        scoringPeriod,
        mine,
        opponent,
        others,
        asOf: iso(now),
      },
      rosters: rostersOf([mine, opponent], new Date(now)),
      standings: {
        playoffTeams: 4,
        rows: FANTASY_TEAMS.map((_, i) => {
          const [wins, losses] = record(i).split('-').map(Number)
          return {
            ...team(i),
            rank: i + 1,
            wins,
            losses,
            ties: 0,
            pointsFor: round2((1620 - i * 61.4) * scale),
            pointsAgainst: round2((1480 + i * 22.7) * scale),
            streak: i % 2 ? 'L1' : 'W2',
            mine: i === 0,
          }
        }),
      },
      leaders: {
        scoringPeriod,
        players: [mine, opponent]
          .flatMap((s) =>
            s.lineup.map(
              ({ injury: _i, breakdown: _b, projected: _p, ...p }) => ({
                espnId: p.espnId,
                headshot: p.headshot,
                playerId: p.playerId,
                name: p.name,
                positionId: p.positionId,
                proTeamId: p.proTeamId,
                teamId: p.teamId,
                teamAbbrev: p.teamAbbrev,
                teamLogo: p.teamLogo,
                starter: p.starter,
                points: p.points ?? 0,
                fantasyTeamId: s.teamId,
                fantasyTeam: s.name,
                mine: s === mine,
              }),
            ),
          )
          .sort((a, b) => b.points - a.points)
          .slice(0, 5),
        categories: [],
        teams: scores
          .map((s) => ({
            teamId: s.teamId,
            name: s.name,
            abbrev: s.abbrev,
            score: s.score,
            mine: s === mine,
          }))
          .sort((a, b) => b.score - a.score),
      },
    }
  })
}

/** The Matchup's score every ten minutes since the Games on now began. */
export function demoRace(
  leagueId: string,
  now: number,
): Array<{ at: string; mine: number; opponent: number }> {
  const round = Math.floor(now / ROUND_MS)
  const from = round * ROUND_MS
  const out = []
  for (let t = from; t <= now; t += 10 * MINUTE) {
    const league = demoWorld(t).leagues.find((l) => l.leagueId === leagueId)
    if (league)
      out.push({
        at: iso(t),
        mine: league.matchup.mine.score,
        opponent: league.matchup.opponent?.score ?? 0,
      })
  }
  return out
}
