/**
 * The `/api/v1` contract (docs/adr/0013, docs/api-v1.md): zod schemas for
 * what each endpoint answers and what `/live` sends. The TypeScript types
 * the web app uses stay the source of truth; the checks at the bottom fail
 * the typecheck the moment a schema and its type drift apart.
 * `bun scripts/export-api-schema.ts` writes these as JSON Schema to
 * api/schema/ for the native client. Inputs are the handlers' own schemas
 * (src/lib/timeline/read.ts, src/lib/games/read.ts), reused as they are.
 *
 * Shared, pure: no server imports.
 */

import { z } from 'zod'
import type { FollowEntry, ViewerState } from '@/lib/viewer/read'
import type { ViewerProfile } from '@/lib/viewer/session'
import type { GameDetail } from '@/lib/games/read'
import type { TimelinePage } from '@/lib/timeline/read'
import type {
  GameSummary,
  TeamRef,
  TimelineEvent,
  TimelineItem,
} from '@/lib/model/timeline'
import type { GameBox } from '@/lib/model/types'
import type {
  KalshiConnection,
  LegView,
  PredictionView,
} from '@/lib/kalshi/read'
import type { Progress } from '@/lib/kalshi/props'
import type { RecordEntry } from '@/lib/kalshi/record'
import type {
  EspnConnection,
  FantasyLeaguePage,
  FantasyLeagueView,
  SleeperConnection,
} from '@/lib/fantasy/read'
import type {
  LeagueMatchup,
  LineupPlayer,
  MatchupSide,
  MatchupView,
} from '@/lib/fantasy/matchup'
import type { CategoryResult } from '@/lib/fantasy/categories'
import type { Standings } from '@/lib/fantasy/standings'
import type { ScoringLeaders } from '@/lib/fantasy/leaders'
import type { LeagueSettings } from '@/lib/model/leagues'
import type { CashOutQuote } from '@/lib/kalshi/cashOutQuote'
import type { CashOutView } from '@/lib/kalshi/cashOutRun'
import type { TradeProposal } from '@/lib/agents/proposal'
import type { TradingState } from '@/lib/agents/trading'
import type { FantasyMove } from '@/lib/fantasy/moves'
import type { MoveOptions, RosterPlayer } from '@/lib/fantasy/rosterMoves'
import type { TokenScope } from '@/lib/agents/tokens'
import type { AvailablePlayer } from '@/lib/fantasy/freeAgents'
import type { AvailableView } from '@/lib/fantasy/availableView'
import { CONFERENCES } from '@/lib/model/leagues'
import { LEAGUES, SIGNIFICANCES } from '@/lib/model/types'

export const leagueSchema = z.enum(LEAGUES).meta({ id: 'League' })

const sideSchema = z.enum(['away', 'home']).meta({ id: 'Side' })

/** League-specific payloads (Play Detail, Situation): any JSON. */
const jsonSchema = z.json().meta({ id: 'Json' })

const scoreSchema = z
  .object({ away: z.number(), home: z.number() })
  .meta({ id: 'Score' })

export const teamRefSchema = z
  .object({
    id: z.string(),
    abbreviation: z.string(),
    logoUrl: z.string().nullable(),
    colors: z.object({ primary: z.string(), secondary: z.string() }).nullish(),
    rank: z.number().nullish(),
    conference: z.enum(CONFERENCES).nullish(),
  })
  .meta({ id: 'TeamRef' })

const namedTeamSchema = teamRefSchema
  .extend({ name: z.string() })
  .meta({ id: 'NamedTeamRef' })

export const timelineItemSchema = z
  .object({
    id: z.string(),
    gameId: z.string(),
    league: leagueSchema,
    sportsDay: z.string(),
    kind: z.enum(['play', 'milestone', 'overturn']),
    side: sideSchema.nullable(),
    sequence: z.number(),
    occurredAt: z.string(),
    segmentLabel: z.string(),
    score: scoreSchema,
    awayTeam: teamRefSchema,
    homeTeam: teamRefSchema,
    description: z.string(),
    playType: z.string().nullable(),
    significance: z.enum(SIGNIFICANCES).nullable(),
    milestone: z
      .enum(['start', 'segment_end', 'final', 'delay', 'postponed'])
      .nullable(),
    status: z.enum(['active', 'overturned']),
    revisedAt: z.string().nullable(),
    overturnOf: z.string().nullable(),
    players: z.array(
      z.object({ id: z.string(), name: z.string(), role: z.string() }),
    ),
    detail: jsonSchema,
  })
  .meta({ id: 'TimelineItem' })

export const gameSummarySchema = z
  .object({
    id: z.string(),
    league: leagueSchema,
    sportsDay: z.string(),
    /** scheduled | live | delayed | final | postponed */
    status: z.string(),
    startsAt: z.string(),
    awayTeam: namedTeamSchema,
    homeTeam: namedTeamSchema,
    score: scoreSchema,
    situation: z
      .object({ segmentLabel: z.string(), detail: jsonSchema })
      .nullable(),
  })
  .meta({ id: 'GameSummary' })

const boxSchema = z
  .object({
    linescore: z.object({
      segments: z.array(z.string()),
      away: z.array(z.number().nullable()),
      home: z.array(z.number().nullable()),
      totalColumns: z.array(z.string()),
      awayTotals: z.array(z.number()),
      homeTotals: z.array(z.number()),
    }),
    tables: z.array(
      z.object({
        side: sideSchema,
        title: z.string(),
        columns: z.array(z.string()),
        rows: z.array(
          z.object({
            player: z.object({ id: z.string().nullable(), name: z.string() }),
            note: z.string().nullable(),
            sub: z.boolean(),
            values: z.array(z.union([z.string(), z.number()])),
          }),
        ),
      }),
    ),
    teamStats: z
      .array(
        z.object({
          label: z.string(),
          away: z.string(),
          home: z.string(),
          compare: z.enum(['rate', 'first', 'clock']).optional(),
          lower: z.boolean().optional(),
        }),
      )
      .optional(),
  })
  .meta({ id: 'GameBox' })

/** `GET /api/v1/timeline` */
export const timelinePageSchema = z
  .object({
    sportsDay: z.string(),
    items: z.array(timelineItemSchema),
    nextBefore: z.string().nullable(),
  })
  .meta({ id: 'TimelinePage' })

/** `GET /api/v1/games` */
export const gamesSchema = z.array(gameSummarySchema).meta({ id: 'Games' })

/** `GET /api/v1/games/:gameId` */
export const gameDetailSchema = z
  .object({
    game: gameSummarySchema,
    box: boxSchema.nullable(),
    items: z.array(timelineItemSchema),
  })
  .meta({ id: 'GameDetail' })

const viewerFollowSchema = z
  .discriminatedUnion('kind', [
    z.object({ kind: z.literal('league'), league: leagueSchema }),
    z.object({ kind: z.literal('team'), teamId: z.string() }),
    z.object({ kind: z.literal('player'), playerId: z.string() }),
  ])
  .meta({ id: 'ViewerFollow' })

const viewerProfileSchema = z
  .object({
    id: z.string(),
    name: z.string(),
    image: z.string().nullable(),
    email: z.string(),
  })
  .meta({ id: 'ViewerProfile' })

const followEntrySchema = z
  .object({
    follow: viewerFollowSchema,
    label: z.string(),
    detail: z.string().nullable(),
    league: leagueSchema,
    logoUrl: z.string().nullable(),
    headshotUrl: z.string().nullish(),
  })
  .meta({ id: 'FollowEntry' })

/** League order: the League row's order, and those left out of All. */
export const leagueSettingsSchema = z
  .object({
    order: z.array(leagueSchema),
    hidden: z.array(leagueSchema),
  })
  .meta({ id: 'LeagueSettings' })

/** `GET /api/v1/me`: the web app's ViewerState, always signed in. */
export const meSchema = z
  .object({
    viewer: viewerProfileSchema,
    follows: z.array(followEntrySchema),
    readAt: z.string().nullable(),
    leagues: leagueSettingsSchema,
    isAdmin: z.boolean().optional(),
    priceDisplay: z.enum(['cents', 'multiplier']).optional(),
    firstRunDone: z.boolean().optional(),
  })
  .meta({ id: 'Me' })

/** One `/live` frame is a JSON array of these. */
export const timelineEventSchema = z
  .discriminatedUnion('type', [
    z.object({ type: z.literal('upsert'), item: timelineItemSchema }),
    z.object({
      type: z.literal('remove'),
      id: z.string(),
      gameId: z.string(),
    }),
    z.object({ type: z.literal('game'), game: gameSummarySchema }),
  ])
  .meta({ id: 'TimelineEvent' })

export const liveFrameSchema = z
  .array(timelineEventSchema)
  .meta({ id: 'LiveFrame' })

// ─── Predictions (read-only; docs/adr/0003) ────────────────────────────────

/** A Viewer's read-only Kalshi key, as linked in the web app. */
const kalshiConnectionSchema = z
  .object({
    keyId: z.string(),
    status: z.enum(['ok', 'error']),
    lastError: z.string().nullable(),
    syncedAt: z.string().nullable(),
    changeDisplay: z.enum(['dollars', 'percent']),
  })
  .meta({ id: 'KalshiConnection' })

const progressSchema = z
  .object({
    current: z.number(),
    target: z.number(),
    label: z.string(),
    margin: z.boolean().optional(),
  })
  .meta({ id: 'Progress' })

const legViewSchema = z
  .object({
    title: z.string(),
    side: z.enum(['yes', 'no']),
    chance: z.number().nullable(),
    status: z.enum(['pending', 'won', 'lost']),
    game: gameSummarySchema.nullable(),
    playerId: z.string().nullable(),
    playerName: z.string().nullable(),
    teamId: z.string().nullable(),
    progress: progressSchema.nullable(),
    eventTicker: z.string().optional(),
  })
  .meta({ id: 'Leg' })

const predictionViewSchema = z
  .object({
    id: z.string(),
    kind: z.enum(['single', 'combo']),
    side: z.enum(['yes', 'no']),
    title: z.string(),
    contracts: z.number(),
    cost: z.number(),
    status: z.enum(['open', 'settled', 'closed']),
    result: z.enum(['won', 'lost', 'void']).nullable(),
    payout: z.number().nullable(),
    pnl: z.number().nullable(),
    openedAt: z.string(),
    settledAt: z.string().nullable(),
    chance: z.number().nullable(),
    entryChance: z.number().nullable(),
    value: z.number().nullable(),
    history: z.array(z.object({ at: z.string(), chance: z.number() })),
    legs: z.array(legViewSchema),
  })
  .meta({ id: 'Prediction' })

const recordEntrySchema = z
  .object({
    id: z.string(),
    kind: z.enum(['single', 'combo']),
    title: z.string(),
    cost: z.number(),
    status: z.enum(['open', 'settled', 'closed']),
    result: z.enum(['won', 'lost', 'void']).nullable(),
    pnl: z.number().nullable(),
    madeAt: z.string(),
    settledAt: z.string().nullable(),
    entryChance: z.number().nullish(),
    legs: z.array(
      z.object({
        series: z.string(),
        playerProp: z.boolean(),
        status: z.enum(['won', 'lost', 'pending']),
      }),
    ),
  })
  .meta({ id: 'RecordEntry' })

/**
 * `GET /api/v1/predictions`: the Predictions screen's main view. Not
 * linked: `linked: false`, `connection: null` and no Predictions.
 */
export const predictionsSchema = z
  .object({
    linked: z.boolean(),
    connection: kalshiConnectionSchema.nullable(),
    predictions: z.array(predictionViewSchema),
  })
  .meta({ id: 'Predictions' })

/** `GET /api/v1/predictions/record`: every Prediction made, compactly. */
export const predictionRecordSchema = z
  .object({ linked: z.boolean(), record: z.array(recordEntrySchema) })
  .meta({ id: 'PredictionRecord' })

// ─── Fantasy (read-only; docs/adr/0004) ────────────────────────────────────

const fantasySportSchema = z
  .enum(['football', 'basketball', 'baseball'])
  .meta({ id: 'FantasySport' })

const lineupPlayerSchema = z
  .object({
    espnId: z.number(),
    sourcePlayerId: z.string().optional(),
    headshot: z.string().nullish(),
    playerId: z.string().nullish(),
    name: z.string(),
    slot: z.string(),
    slotId: z.number(),
    positionId: z.number().nullable(),
    starter: z.boolean(),
    points: z.number().nullable(),
    projected: z.number().nullable(),
    proTeamId: z.number().nullable(),
    injury: z.string().nullable(),
    owned: z.number().optional(),
    breakdown: z.array(
      z.object({
        statId: z.number(),
        label: z.string().optional(),
        value: z.number(),
        points: z.number(),
      }),
    ),
    dayLine: z
      .array(z.object({ label: z.string(), value: z.string() }))
      .nullish(),
    dayStats: z.record(z.string(), z.number()).nullish(),
    teamId: z.string().nullish(),
    teamLogo: z.string().nullish(),
    teamAbbrev: z.string().nullish(),
  })
  .meta({ id: 'LineupPlayer' })

const matchupSideSchema = z
  .object({
    teamId: z.number(),
    name: z.string(),
    abbrev: z.string(),
    logo: z.string().nullable(),
    record: z.string().nullable(),
    score: z.number(),
    projected: z.number().nullable(),
    lineup: z.array(lineupPlayerSchema),
    summary: z.array(lineupPlayerSchema).nullish(),
  })
  .meta({ id: 'MatchupSide' })

const categoryResultSchema = z
  .object({
    statId: z.number(),
    label: z.string(),
    reverse: z.boolean(),
    mine: z.string(),
    opponent: z.string(),
    mineValue: z.number().nullish(),
    opponentValue: z.number().nullish(),
    leader: z.enum(['mine', 'opponent', 'tie']).nullable(),
  })
  .meta({ id: 'CategoryResult' })

const leagueMatchupSideSchema = z.object({
  teamId: z.number(),
  name: z.string(),
  abbrev: z.string(),
  logo: z.string().nullable(),
  record: z.string().nullable(),
  score: z.number(),
})

const leagueMatchupSchema = z
  .object({
    left: leagueMatchupSideSchema,
    right: leagueMatchupSideSchema.nullable(),
    ties: z.number().optional(),
  })
  .meta({ id: 'LeagueMatchup' })

const matchupViewSchema = z
  .object({
    sport: fantasySportSchema,
    leagueName: z.string(),
    scoringType: z.string(),
    matchupPeriod: z.number(),
    scoringPeriod: z.number(),
    mine: matchupSideSchema,
    opponent: matchupSideSchema.nullable(),
    categories: z.array(categoryResultSchema).nullish(),
    ties: z.number().optional(),
    today: z.array(categoryResultSchema).nullish(),
    days: z.array(z.number()).optional(),
    others: z.array(leagueMatchupSchema).optional(),
    asOf: z.string().optional(),
  })
  .meta({ id: 'Matchup' })

const fantasyLeagueViewSchema = z
  .object({
    id: z.string(),
    sport: fantasySportSchema,
    provider: z.enum(['espn', 'sleeper']),
    name: z.string(),
    teamName: z.string().nullable(),
    enabled: z.boolean(),
    whoHasEnabled: z.boolean(),
    lastError: z.string().nullable(),
    updatedAt: z.string(),
    matchup: matchupViewSchema.nullable(),
  })
  .meta({ id: 'FantasyLeague' })

const standingsSchema = z
  .object({
    rows: z.array(
      z.object({
        teamId: z.number(),
        name: z.string(),
        abbrev: z.string(),
        logo: z.string().nullable(),
        rank: z.number(),
        wins: z.number(),
        losses: z.number(),
        ties: z.number(),
        pointsFor: z.number().nullable(),
        pointsAgainst: z.number().nullable(),
        streak: z.string().nullable(),
        mine: z.boolean(),
      }),
    ),
    playoffTeams: z.number().nullable(),
  })
  .meta({ id: 'Standings' })

const leaderPlayerSchema = z
  .object({
    espnId: z.number(),
    sourcePlayerId: z.string().optional(),
    headshot: z.string().nullish(),
    playerId: z.string().nullish(),
    name: z.string(),
    positionId: z.number().nullable(),
    proTeamId: z.number().nullable(),
    teamId: z.string().nullish(),
    teamAbbrev: z.string().nullish(),
    teamLogo: z.string().nullish(),
    starter: z.boolean(),
    points: z.number(),
    fantasyTeamId: z.number(),
    fantasyTeam: z.string(),
    mine: z.boolean(),
  })
  .meta({ id: 'LeaderPlayer' })

const categoryLeadersSchema = z
  .object({
    statId: z.number(),
    label: z.string(),
    reverse: z.boolean(),
    minimum: z.string().optional(),
    players: z.array(
      leaderPlayerSchema.extend({
        value: z.string(),
        parts: z.string().optional(),
      }),
    ),
  })
  .meta({ id: 'CategoryLeaders' })

const teamCategoryLeadersSchema = z
  .object({
    statId: z.number(),
    label: z.string(),
    reverse: z.boolean(),
    teams: z.array(
      z.object({
        teamId: z.number(),
        name: z.string(),
        abbrev: z.string(),
        value: z.string(),
        mine: z.boolean(),
      }),
    ),
  })
  .meta({ id: 'TeamCategoryLeaders' })

const scoringLeadersSchema = z
  .object({
    scoringPeriod: z.number(),
    players: z.array(leaderPlayerSchema),
    positions: z
      .array(
        z.object({
          positionId: z.number(),
          players: z.array(leaderPlayerSchema),
        }),
      )
      .optional(),
    categories: z.array(categoryLeadersSchema),
    matchupCategories: z.array(categoryLeadersSchema).optional(),
    teamCategories: z.array(teamCategoryLeadersSchema).optional(),
    matchupTeamCategories: z.array(teamCategoryLeadersSchema).optional(),
    teams: z.array(
      z.object({
        teamId: z.number(),
        name: z.string(),
        abbrev: z.string(),
        score: z.number(),
        mine: z.boolean(),
      }),
    ),
  })
  .meta({ id: 'ScoringLeaders' })

const espnConnectionSchema = z
  .object({
    status: z.enum(['ok', 'error']),
    lastError: z.string().nullable(),
    syncedAt: z.string().nullable(),
    movesEnabled: z.boolean(),
  })
  .meta({ id: 'EspnConnection' })

const sleeperConnectionSchema = z
  .object({
    username: z.string(),
    status: z.enum(['ok', 'error']),
    lastError: z.string().nullable(),
    syncedAt: z.string().nullable(),
  })
  .meta({ id: 'SleeperConnection' })

/**
 * `GET /api/v1/fantasy`: the Viewer's ESPN and Sleeper links and their
 * leagues, each with its Matchup. Neither linked: `linked: false`, both
 * connections null and no leagues.
 */
export const fantasySchema = z
  .object({
    linked: z.boolean(),
    espn: espnConnectionSchema.nullable(),
    sleeper: sleeperConnectionSchema.nullable(),
    leagues: z.array(fantasyLeagueViewSchema),
  })
  .meta({ id: 'Fantasy' })

/** `GET /api/v1/fantasy/:leagueId`: one league's page. */
export const fantasyLeaguePageSchema = z
  .object({
    league: fantasyLeagueViewSchema,
    standings: standingsSchema.nullable(),
    leaders: scoringLeadersSchema.nullable(),
  })
  .meta({ id: 'FantasyLeaguePage' })

// ─── Actions (docs/adr/0013, "Actions from native") ─────────────────────────

/** `POST /api/v1/follows`: every Follow, after the change. */
export const followsSchema = z.array(followEntrySchema).meta({ id: 'Follows' })

const moneySchema = {
  gross: z.number(),
  fees: z.number(),
  net: z.number(),
}

/** `POST /api/v1/predictions/{id}/cash-out/quote`. */
export const cashOutQuoteSchema = z
  .object({
    kind: z.enum(['single', 'combo']),
    cashOutId: z.string(),
    predictionId: z.string(),
    side: z.enum(['yes', 'no']),
    count: z.number(),
    quote: z
      .object({
        quoteId: z.string(),
        price: z.number(),
        limitPrice: z.number(),
        ...moneySchema,
        minProceeds: z.number(),
      })
      .nullable(),
    expiresAt: z.string(),
    error: z.string().nullable(),
  })
  .meta({ id: 'CashOutQuote' })

/** A cash out as it stands: the web's CashOutView. */
export const cashOutViewSchema = z
  .object({
    id: z.string(),
    status: z.enum([
      'quoting',
      'accepted',
      'placing',
      'filled',
      'partial',
      'unfilled',
      'failed',
      'expired',
      'unknown',
    ]),
    kind: z.enum(['single', 'combo']),
    side: z.enum(['yes', 'no']),
    count: z.number(),
    filledCount: z.number().nullable(),
    avgPriceDollars: z.number().nullable(),
    feesDollars: z.number().nullable(),
    quote: z
      .object({ id: z.string(), price: z.number(), ...moneySchema })
      .nullable(),
    error: z.string().nullable(),
  })
  .meta({ id: 'CashOut' })

/** An Agent's proposed Kalshi order (docs/adr/0008), as kept. */
const tradeProposalSchema = z
  .object({
    id: z.string(),
    viewerId: z.string(),
    tokenId: z.string(),
    agentName: z.string(),
    marketTicker: z.string(),
    marketTitle: z.string(),
    side: z.enum(['yes', 'no']),
    action: z.enum(['buy', 'sell']),
    count: z.number(),
    limitCents: z.number(),
    maxCostDollars: z.number(),
    note: z.string().nullable(),
    status: z.enum([
      'pending',
      'rejected',
      'cancelled',
      'expired',
      'placing',
      'filled',
      'partial',
      'unfilled',
      'failed',
      'unknown',
    ]),
    createdAt: z.string(),
    expiresAt: z.string(),
    decidedAt: z.string().nullable(),
    approvedDay: z.string().nullable(),
    orderId: z.string().nullable(),
    filledCount: z.number().nullable(),
    avgPriceDollars: z.number().nullable(),
    feesDollars: z.number().nullable(),
    error: z.string().nullable(),
    deviceTokenId: z.string().nullable(),
    deviceName: z.string().nullable(),
  })
  .meta({ id: 'TradeProposal' })

/** `GET /api/v1/trades`: the Agents page's trading. */
export const tradingSchema = z
  .object({
    key: z
      .object({
        keyId: z.string(),
        maxOrderDollars: z.number(),
        maxDailyDollars: z.number(),
        connectedAt: z.string(),
      })
      .nullable(),
    spentToday: z.number(),
    trades: z.array(tradeProposalSchema),
  })
  .meta({ id: 'Trading' })

/** `POST /api/v1/trades/{id}/approve` and `…/reject` (null: not waiting). */
export const tradeDecisionSchema = tradeProposalSchema
  .nullable()
  .meta({ id: 'TradeDecision' })

const movePlayerSchema = z
  .object({ espnId: z.number(), name: z.string() })
  .meta({ id: 'MovePlayer' })

/** A roster move as kept, with its outcome (docs/adr/0010). */
export const fantasyMoveSchema = z
  .object({
    id: z.string(),
    kind: z.enum(['add', 'claim', 'drop']),
    add: movePlayerSchema.nullable(),
    drop: movePlayerSchema.nullable(),
    bid: z.number().nullable(),
    status: z.enum([
      'sending',
      'done',
      'pending',
      'lost',
      'refused',
      'unknown',
    ]),
    reason: z.string().nullable(),
    createdAt: z.string(),
    updatedAt: z.string(),
  })
  .meta({ id: 'FantasyMove' })

const rosterPlayerSchema = lineupPlayerSchema
  .pick({
    espnId: true,
    sourcePlayerId: true,
    headshot: true,
    playerId: true,
    name: true,
    positionId: true,
    proTeamId: true,
    teamId: true,
    teamAbbrev: true,
    teamLogo: true,
    slot: true,
    starter: true,
    injury: true,
  })
  .meta({ id: 'RosterPlayer' })

/** `GET /api/v1/fantasy/{leagueId}/moves`: what the move sheet offers. */
export const moveOptionsSchema = z
  .object({
    enabled: z.boolean(),
    roster: z.array(rosterPlayerSchema),
    budget: z
      .object({ left: z.number(), total: z.number(), minimum: z.number() })
      .nullable(),
    moves: z.array(fantasyMoveSchema),
  })
  .meta({ id: 'MoveOptions' })

const spanStatsSchema = z
  .object({
    stats: z.record(z.string(), z.number()).nullable(),
    points: z.number().nullable(),
    average: z.number().nullable(),
  })
  .meta({ id: 'SpanStats' })

/** One of a league's Available players: what a roster add picks from. */
const availablePlayerSchema = lineupPlayerSchema
  .pick({
    espnId: true,
    sourcePlayerId: true,
    headshot: true,
    playerId: true,
    name: true,
    positionId: true,
    proTeamId: true,
    teamId: true,
    teamAbbrev: true,
    teamLogo: true,
    injury: true,
  })
  .extend({
    owned: z.number().nullable(),
    ownedChange: z.number().nullable(),
    waivers: z.boolean(),
    projected: z.number().nullable(),
    stats: z
      .object({
        season: spanStatsSchema.nullable(),
        recent: spanStatsSchema.nullable(),
      })
      .optional(),
    nextGame: z
      .object({
        startsAt: z.number(),
        opponent: z.string().nullable(),
        home: z.boolean(),
        tbd: z.boolean(),
      })
      .nullish(),
  })
  .meta({ id: 'AvailablePlayer' })

/** `GET /api/v1/fantasy/{leagueId}/players`: a page of the Players tab. */
export const fantasyPlayersSchema = z
  .object({
    provider: z.enum(['espn', 'sleeper']),
    sport: fantasySportSchema,
    order: z.enum(['owned', 'projected']),
    recentLabel: z.string().nullable(),
    perGame: z.boolean(),
    positions: z.array(
      z.object({ label: z.string(), ids: z.array(z.number()) }),
    ),
    position: z.string().nullable(),
    span: z.enum(['season', 'recent']),
    found: z.number(),
    tables: z.array(
      z.object({
        title: z.string().nullable(),
        columns: z.array(
          z.object({
            key: z.string(),
            label: z.string(),
            reverse: z.boolean(),
          }),
        ),
        sort: z.string().nullable(),
        total: z.number(),
        players: z.array(
          availablePlayerSchema.extend({
            cells: z.record(z.string(), z.string()),
          }),
        ),
      }),
    ),
    offset: z.number(),
    limit: z.number(),
    more: z.boolean(),
  })
  .meta({ id: 'FantasyPlayers' })

export const API_ERROR_CODES = [
  'bad_request',
  'unauthorized',
  'forbidden',
  'missing_scope',
  'not_found',
  'method_not_allowed',
  'idempotency_in_progress',
  'idempotency_mismatch',
  'price_moved',
  'quote_expired',
  'rate_limited',
  'internal',
] as const
export type ApiErrorCode = (typeof API_ERROR_CODES)[number]

/** Every non-2xx answer from `/api/v1`. */
export const apiErrorSchema = z
  .object({
    error: z.object({
      code: z.enum(API_ERROR_CODES),
      message: z.string(),
      /** With `missing_scope`: the scope the token needs. */
      scope: z.enum(['read', 'account', 'trade', 'roster']).optional(),
    }),
  })
  .meta({ id: 'ApiError' })
export type ApiError = z.output<typeof apiErrorSchema>

/** Everything api/schema/ holds, by file name. */
export const API_SCHEMAS = {
  'me.response': meSchema,
  'timeline.response': timelinePageSchema,
  'games.response': gamesSchema,
  'game-detail.response': gameDetailSchema,
  'predictions.response': predictionsSchema,
  'prediction-record.response': predictionRecordSchema,
  'fantasy.response': fantasySchema,
  'fantasy-league.response': fantasyLeaguePageSchema,
  'follows.response': followsSchema,
  'league-order.response': leagueSettingsSchema,
  'cash-out-quote.response': cashOutQuoteSchema,
  'cash-out.response': cashOutViewSchema,
  'trades.response': tradingSchema,
  'trade-decision.response': tradeDecisionSchema,
  'roster-moves.response': moveOptionsSchema,
  'fantasy-players.response': fantasyPlayersSchema,
  'roster-move.response': fantasyMoveSchema,
  'live.frame': liveFrameSchema,
  error: apiErrorSchema,
} as const

// Drift checks: each schema's output type and the web app's type must be
// assignable both ways, or the typecheck fails here.
type Same<TLeft, TRight> = [TLeft] extends [TRight]
  ? [TRight] extends [TLeft]
    ? true
    : false
  : false
function same<T extends true>(): T | undefined {
  return undefined
}
same<Same<z.output<typeof teamRefSchema>, TeamRef>>()
same<Same<z.output<typeof timelineItemSchema>, TimelineItem>>()
same<Same<z.output<typeof gameSummarySchema>, GameSummary>>()
same<Same<z.output<typeof boxSchema>, GameBox>>()
same<Same<z.output<typeof timelinePageSchema>, TimelinePage>>()
same<Same<z.output<typeof gameDetailSchema>, GameDetail>>()
same<Same<z.output<typeof viewerProfileSchema>, ViewerProfile>>()
same<Same<z.output<typeof meSchema>, ViewerState & { viewer: ViewerProfile }>>()
same<Same<z.output<typeof timelineEventSchema>, TimelineEvent>>()
same<Same<z.output<typeof kalshiConnectionSchema>, KalshiConnection>>()
same<Same<z.output<typeof progressSchema>, Progress>>()
same<Same<z.output<typeof legViewSchema>, LegView>>()
same<Same<z.output<typeof predictionViewSchema>, PredictionView>>()
same<Same<z.output<typeof recordEntrySchema>, RecordEntry>>()
same<Same<z.output<typeof lineupPlayerSchema>, LineupPlayer>>()
same<Same<z.output<typeof matchupSideSchema>, MatchupSide>>()
same<Same<z.output<typeof categoryResultSchema>, CategoryResult>>()
same<Same<z.output<typeof leagueMatchupSchema>, LeagueMatchup>>()
same<Same<z.output<typeof matchupViewSchema>, MatchupView>>()
same<Same<z.output<typeof standingsSchema>, Standings>>()
same<Same<z.output<typeof scoringLeadersSchema>, ScoringLeaders>>()
same<Same<z.output<typeof espnConnectionSchema>, EspnConnection>>()
same<Same<z.output<typeof sleeperConnectionSchema>, SleeperConnection>>()
same<Same<z.output<typeof fantasyLeagueViewSchema>, FantasyLeagueView>>()
same<Same<z.output<typeof fantasyLeaguePageSchema>, FantasyLeaguePage>>()
same<Same<z.output<typeof followEntrySchema>, FollowEntry>>()
same<Same<z.output<typeof leagueSettingsSchema>, LeagueSettings>>()
same<Same<z.output<typeof cashOutQuoteSchema>, CashOutQuote>>()
same<Same<z.output<typeof cashOutViewSchema>, CashOutView>>()
same<Same<z.output<typeof tradeProposalSchema>, TradeProposal>>()
same<Same<z.output<typeof tradingSchema>, TradingState>>()
same<Same<z.output<typeof fantasyMoveSchema>, FantasyMove>>()
same<Same<z.output<typeof rosterPlayerSchema>, RosterPlayer>>()
same<Same<z.output<typeof moveOptionsSchema>, MoveOptions>>()
same<Same<TokenScope, NonNullable<ApiError['error']['scope']>>>()
same<Same<z.output<typeof availablePlayerSchema>, AvailablePlayer>>()
same<Same<z.output<typeof fantasyPlayersSchema>, AvailableView>>()
