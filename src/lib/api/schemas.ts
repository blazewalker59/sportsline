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
import type { ViewerState } from '@/lib/viewer/read'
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

/** `GET /api/v1/me`: the web app's ViewerState, always signed in. */
export const meSchema = z
  .object({
    viewer: viewerProfileSchema,
    follows: z.array(
      z.object({
        follow: viewerFollowSchema,
        label: z.string(),
        detail: z.string().nullable(),
        league: leagueSchema,
        logoUrl: z.string().nullable(),
        headshotUrl: z.string().nullish(),
      }),
    ),
    readAt: z.string().nullable(),
    leagues: z.object({
      order: z.array(leagueSchema),
      hidden: z.array(leagueSchema),
    }),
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

export const API_ERROR_CODES = [
  'bad_request',
  'unauthorized',
  'not_found',
  'method_not_allowed',
  'rate_limited',
  'internal',
] as const
export type ApiErrorCode = (typeof API_ERROR_CODES)[number]

/** Every non-2xx answer from `/api/v1`. */
export const apiErrorSchema = z
  .object({
    error: z.object({ code: z.enum(API_ERROR_CODES), message: z.string() }),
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
