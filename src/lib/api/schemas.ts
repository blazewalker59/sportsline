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
import { LEAGUES, SIGNIFICANCES } from '@/lib/model/types'
import { CONFERENCES } from '@/lib/model/leagues'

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
