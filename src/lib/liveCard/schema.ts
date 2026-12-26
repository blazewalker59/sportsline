/**
 * The iPhone Live Activity's contract (docs/adr/0017, docs/api-v1.md, "The
 * Live Activity"): what a card says, and what the app sends about it.
 * Plain numbers, strings, booleans, objects and lists only, since the
 * system decodes a push by itself. Fields are only ever added.
 */

import { z } from 'zod'

const int = () => z.number().int()
const text = (max: number) => z.string().max(max)

const cardTeamSchema = z.object({
  abbr: text(5),
  /** One of the app's own logos ("nfl/buf"), or null: a badge in `color`. */
  logo: z.string().nullable(),
  color: z
    .string()
    .regex(/^#[0-9A-F]{6}$/)
    .nullable(),
  score: int(),
})

const cardGameSchema = z.object({
  id: z.string(),
  league: z.string(),
  state: z.enum(['live', 'delayed', 'final']),
  /** "Q4", "Half", "Top 7", "End P2"; null when final. */
  period: text(8).nullable(),
  /** As of `at`, never ticking. */
  clock: text(5).nullable(),
  away: cardTeamSchema,
  home: cardTeamSchema,
  /** The home Team's chance to win, 0–100, where the Source gives one. */
  winChance: int().min(0).max(100).nullish(),
  /** What a tap opens, as in an Alert. */
  url: text(300),
})

const whole = () => int().nullish()

const cardLegSchema = z.object({
  /** A Player's last name, a Team's nickname, or "Total". */
  name: text(20),
  /** "pts", "under 10 pts", "spread", "win", "first basket". */
  stat: text(22),
  now: whole(),
  target: whole(),
  /** For their side, 0–100; null unless open. */
  chance: int().min(0).max(100).nullish(),
  state: z.enum(['open', 'hit', 'missed', 'paused', 'void']),
})

const cardStarterSchema = z.object({
  name: text(20),
  /** "2 PTS 4 REB" */
  line: text(22),
  /** Fantasy points; null in a category league. */
  points: text(6).nullish(),
})

const cardStakeSchema = z.object({
  kind: z.enum(['fantasy', 'prediction']),
  name: text(28),
  versus: text(28).nullable(),
  mine: text(12).nullable(),
  theirs: text(12).nullable(),
  value: text(12).nullable(),
  url: text(300),
  /** A Prediction's Legs, in its own order. */
  legs: z.array(cardLegSchema).max(5).optional(),
  /** Legs that didn't fit. */
  moreLegs: int().min(0).optional(),
  /** A Matchup's: the Viewer's own Starters in the first Game. */
  starters: z.array(cardStarterSchema).max(3).optional(),
})

export const cardStateSchema = z
  .object({
    v: z.literal(1),
    /** When these facts were read, epoch seconds. */
    at: int(),
    /** In the order to show; the first is the large one. */
    games: z.array(cardGameSchema).min(1).max(4),
    /** Others of the Viewer's that are on but don't fit. */
    more: int().min(0),
    /** About the first Game. */
    line: z
      .object({
        text: text(90),
        /** A moment lit the card, and this is it. */
        moment: z.boolean(),
        /** The side that just scored. */
        scored: z.enum(['away', 'home']).nullable(),
      })
      .nullable(),
    /** The Viewer's Matchup and Prediction on the first Game. */
    stakes: z.array(cardStakeSchema).max(2),
  })
  .meta({ id: 'LiveCardState' })

export type CardState = z.output<typeof cardStateSchema>
export type CardStateGame = CardState['games'][number]
export type CardStake = CardState['stakes'][number]
export type CardLeg = z.output<typeof cardLegSchema>
export type CardStarter = z.output<typeof cardStarterSchema>

export const cardPhoneSchema = z
  .object({
    /** Live Activities are switched on here, for this Viewer. */
    available: z.boolean(),
    /** This phone's start token is kept, and its Alerts are on. */
    on: z.boolean(),
  })
  .meta({ id: 'LiveCardPhone' })

export const currentCardSchema = cardPhoneSchema
  .extend({
    /** The one card that should be up; the app ends any other. */
    cardId: z.string().nullable(),
    /** The last push's `timestamp`, epoch seconds. */
    timestamp: int().nullable(),
    state: cardStateSchema.nullable(),
    /** Their live Games `POST /live-activity/show` would put on a card now. */
    canShow: z.array(z.string()),
  })
  .meta({ id: 'LiveCardCurrent' })

const environment = z.enum(['production', 'sandbox'])

/** An ActivityKit token in hex; Apple doesn't promise its length. */
const activityToken = z
  .string()
  .min(64)
  .max(400)
  .regex(/^(?:[0-9A-Fa-f]{2})+$/, 'Not a token in hex')
  .transform((t) => t.toLowerCase())

export const cardPhoneInput = z.object({ environment })
export const cardShowInput = z.object({
  environment,
  /** The Game to make large; left out when none was chosen. */
  gameId: z.string().min(1).max(200).optional(),
})
export const cardStartTokenInput = z.object({
  environment,
  startToken: activityToken,
  /** Whether iOS lets the app update a card often. */
  frequentUpdates: z.boolean(),
  /** iOS's major version. */
  ios: z.number().int().min(17).max(99),
  /** The newest state the app can draw: 4 knows a `void` Leg. None is 3. */
  revision: z.number().int().min(1).max(1_000).optional(),
})
export const cardIdInput = z.string().min(1).max(64)
export const cardUpdateTokenInput = z.object({ updateToken: activityToken })
export const cardRemovedInput = z.object({
  reason: z.enum(['dismissed', 'ended']),
})
