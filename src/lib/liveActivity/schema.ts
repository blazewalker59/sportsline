/**
 * The Live Activity settings' contract (docs/adr/0014), shared by the web's
 * server functions and `/api/v1/live-activity`. Shared, pure: no server
 * imports.
 */

import { z } from 'zod'

export const liveActivityModeSchema = z
  .enum(['auto', 'game', 'fantasy', 'off'])
  .meta({ id: 'LiveActivityMode' })

export const liveActivityStyleSchema = z
  .enum(['standard', 'ring', 'hero', 'terminal', 'steps'])
  .meta({ id: 'LiveActivityStyle' })

/** `POST /api/v1/live-activity`: what the card follows, and its layout. */
export const liveActivityInput = z
  .object({
    mode: liveActivityModeSchema,
    /** With `game`: the Game to pin. */
    pinnedGameId: z.string().max(120).nullish(),
    /** With `fantasy`: the Fantasy league (its row id) whose Matchup to pin. */
    pinnedLeagueRowId: z.string().max(120).nullish(),
    style: liveActivityStyleSchema,
  })
  .refine((s) => s.mode !== 'game' || Boolean(s.pinnedGameId), {
    message: 'Pick a Game to pin',
    path: ['pinnedGameId'],
  })
  .refine((s) => s.mode !== 'fantasy' || Boolean(s.pinnedLeagueRowId), {
    message: 'Pick a Matchup to pin',
    path: ['pinnedLeagueRowId'],
  })
  .meta({ id: 'LiveActivityInput' })

export const liveActivitySettingsSchema = z
  .object({
    mode: liveActivityModeSchema,
    pinnedGameId: z.string().nullable(),
    pinnedLeagueRowId: z.string().nullable(),
    style: liveActivityStyleSchema,
  })
  .meta({ id: 'LiveActivitySettings' })

/** `GET /api/v1/live-activity`: the settings, what's showing, and choices. */
export const liveActivityViewSchema = z
  .object({
    settings: liveActivitySettingsSchema,
    /** A Hark webhook is set up for this Viewer (the owner's secret). */
    configured: z.boolean(),
    status: z.object({
      /** "Showing KC @ DEN", "Nothing live to show", "Off". */
      message: z.string(),
      /** The card's title while one is on the phone. */
      showing: z.string().nullable(),
      /** What it follows: `game:<id>` or `fantasy:<leagueRowId>`. */
      focus: z.string().nullable(),
      /** The last request Hark refused or that failed, redacted. */
      lastError: z.object({ at: z.string(), message: z.string() }).nullable(),
      lastSentAt: z.string().nullable(),
    }),
    /** Today's Games to pin, live first. */
    games: z.array(
      z.object({ id: z.string(), label: z.string(), status: z.string() }),
    ),
    /** Fantasy leagues with a Matchup to pin. */
    matchups: z.array(z.object({ id: z.string(), label: z.string() })),
  })
  .meta({ id: 'LiveActivityView' })

/** `POST /api/v1/live-activity/test`. */
export const liveActivityTestSchema = z
  .object({
    sent: z.boolean(),
    /** Starts are a minute apart: try again after this many seconds. */
    retryInSeconds: z.number().int().nullable(),
    message: z.string(),
  })
  .meta({ id: 'LiveActivityTest' })

export type LiveActivityInput = z.output<typeof liveActivityInput>
export type LiveActivitySettings = z.output<typeof liveActivitySettingsSchema>
export type LiveActivityView = z.output<typeof liveActivityViewSchema>
export type LiveActivityTest = z.output<typeof liveActivityTestSchema>
