/**
 * The `/api/v1` contract for the entity screens (docs/api-v1.md, "Entity
 * screens"): a Play, a Player, a Team, the Follows search and Alert
 * levels. Kept beside ./schemas (whose named types it reuses) and, like
 * it, the single source of these shapes: the web's own types for them
 * (PlayDetail, PlayerPage, PlayerDetail, TeamPage, AlertLevels…) are
 * `z.output` of the schemas here, re-exported from their old modules.
 *
 * Shared, pure: no server imports. Client code imports with `import type`.
 */

import { z } from 'zod'
import {
  fantasyLeagueViewSchema,
  followEntrySchema,
  gameSummarySchema,
  leagueSchema,
  lineupPlayerSchema,
  predictionViewSchema,
  teamRefSchema,
  timelineItemSchema,
  timelinePlayerSchema,
} from './schemas'
import { CONFERENCES } from '@/lib/model/leagues'
import { cardPhoneSchema, currentCardSchema } from '@/lib/liveCard/schema'

const int = () => z.number().int()

const gameStatusSchema = z
  .enum(['scheduled', 'live', 'delayed', 'final', 'postponed'])
  .meta({ id: 'GameStatus' })

// ─── Play ──────────────────────────────────────────────────────────────────

/** `GET /api/v1/plays/{playId}`: a Play, its Game, and who was in it. */
export const playDetailViewSchema = z
  .object({
    item: timelineItemSchema,
    game: gameSummarySchema,
    /** Each Involved Player, in the Play's order. */
    players: z.array(
      z.object({
        player: timelinePlayerSchema,
        /**
         * Their in-Game stat lines as of this Play ("2-3, HR, 2 RBI"):
         * MLB Plays only, else empty.
         */
        lines: z.array(z.string()),
        headshotUrl: z.string().nullable(),
        /** Their current Team (for the photo's badge), when known. */
        team: teamRefSchema.nullable(),
      }),
    ),
  })
  .meta({ id: 'PlayDetailView' })

// ─── Player ────────────────────────────────────────────────────────────────

export const playerProfileSchema = z
  .object({
    id: z.string(),
    name: z.string(),
    league: leagueSchema,
    position: z.string().nullable(),
    headshotUrl: z.string().nullable(),
    /** Their current Team, when known. */
    team: teamRefSchema.extend({ name: z.string() }).nullable(),
  })
  .meta({ id: 'PlayerProfile' })

/** `GET /api/v1/players/{playerId}/plays`: Plays naming them, newest first. */
export const playerPageSchema = z
  .object({
    player: playerProfileSchema,
    /** Up to 50 Plays naming the Player, newest first. */
    items: z.array(timelineItemSchema),
    /** Pass as `before` for the next page; null at the end. */
    nextBefore: z.string().nullable(),
  })
  .meta({ id: 'PlayerPage' })

/** A Player at a glance, from their Source (a Player's page and sheet). */
export const playerOverviewSchema = z
  .object({
    /** Season stats, e.g. "2026 Passing": labelled values. */
    season: z
      .object({
        title: z.string(),
        /** `group` splits a mixed line: Passing, then Rushing. */
        stats: z.array(
          z.object({
            label: z.string(),
            value: z.string(),
            group: z.string().optional(),
          }),
        ),
      })
      .nullable(),
    /** Recent Games, newest first, each with the Player's line. */
    recent: z.array(
      z.object({
        date: z.string(),
        opponent: z.string(),
        home: z.boolean(),
        result: z.string().nullable(),
        score: z.string().nullable(),
        line: z.string(),
        /** The game's headline stat (form.label), for the form chart. */
        value: z.number().nullable(),
      }),
    ),
    /**
     * What the form chart shows: the headline stat ("Rec yds", "PTS", "K")
     * and its season per-game average (or the recent games' mean).
     */
    form: z
      .object({
        label: z.string(),
        average: z.number().nullable(),
        /** "Season avg" or "5-game avg". */
        averageLabel: z.string(),
      })
      .nullable(),
    next: z
      .object({ date: z.string(), opponent: z.string(), home: z.boolean() })
      .nullable(),
    news: z.array(
      z.object({
        headline: z.string(),
        published: z.string().nullable(),
        url: z.string().nullable(),
      }),
    ),
    /** The latest fantasy note (e.g. Rotowire's), if any. */
    note: z
      .object({ headline: z.string(), story: z.string().nullable() })
      .nullable(),
    /** Fantasy standing, e.g. "QB15 · 90% owned". */
    fantasy: z.string().nullable(),
  })
  .meta({ id: 'PlayerOverview' })

/** One box-score table's row for the Player: "Passing", C/ATT 18/27 … */
export const playerLineSchema = z
  .object({
    title: z.string(),
    columns: z.array(z.string()),
    values: z.array(z.union([z.string(), z.number()])),
  })
  .meta({ id: 'PlayerLine' })

/** `GET /api/v1/players/{playerId}/detail` */
export const playerDetailSchema = z
  .object({
    /** From the Source; null when it has none or can't be reached. */
    overview: playerOverviewSchema.nullable(),
    /** Their Team's Game: live now, else the next one, else today's Final. */
    game: gameSummarySchema.nullable(),
    /** Their rows in that Game's box score. */
    line: z.array(playerLineSchema),
  })
  .meta({ id: 'PlayerDetail' })

/** The Viewer's Fantasy team the Player is on, or the one facing it. */
export const playerFantasyEntrySchema = z
  .object({
    league: fantasyLeagueViewSchema.pick({
      id: true,
      sport: true,
      provider: true,
      name: true,
      teamName: true,
    }),
    /** `mine`: on the Viewer's team; `opponent`: facing them this week. */
    side: z.enum(['mine', 'opponent']),
    /** That Fantasy team's name. */
    team: z.string(),
    player: lineupPlayerSchema,
  })
  .meta({ id: 'PlayerFantasyEntry' })

/** One of the Viewer's Fantasy leagues where a team has the Player. */
export const playerRosterSchema = z
  .object({
    league: fantasyLeagueViewSchema.pick({
      id: true,
      sport: true,
      provider: true,
      name: true,
    }),
    /** The Fantasy team that has them (not their real one). */
    team: z.string(),
    /** It's the Viewer's own. */
    mine: z.boolean(),
  })
  .meta({ id: 'PlayerRoster' })

/** Who has the Player across the Viewer's own Fantasy leagues. */
export const playerRostersSchema = z
  .object({
    teams: z.array(playerRosterSchema),
    /** The names of leagues that couldn't be checked: say so, not "available". */
    unread: z.array(z.string()),
  })
  .meta({ id: 'PlayerRosters' })

/**
 * `GET /api/v1/players/{playerId}`: the Player screen's first load: who
 * they are, their latest Plays, and the Viewer's stake in them.
 */
export const playerScreenSchema = playerPageSchema
  .extend({
    /** The Viewer's open Predictions with a Leg on this Player. */
    predictions: z.array(predictionViewSchema),
    /** The Viewer's Matchups this week with this Player on either side. */
    fantasy: z.array(playerFantasyEntrySchema),
    /** Every league of the Viewer's where a team has the Player. */
    rosters: playerRostersSchema,
  })
  .meta({ id: 'PlayerScreen' })

// ─── Team ──────────────────────────────────────────────────────────────────

export const teamProfileSchema = z
  .object({
    id: z.string(),
    name: z.string(),
    abbreviation: z.string(),
    logoUrl: z.string().nullable(),
    league: leagueSchema,
    colors: z.object({ primary: z.string(), secondary: z.string() }).nullable(),
    /** College football: this week's AP rank, if ranked. */
    rank: int().nullable(),
    conference: z.enum(CONFERENCES).nullable(),
    /** From the season's Finals: "10–7", or "6–2–1" in the NHL (OT losses). */
    record: z.string().nullable(),
  })
  .meta({ id: 'TeamProfile' })

export const teamGameSchema = z
  .object({
    sourceGameId: z.string(),
    /**
     * Sportsline's id when the Game is stored (open it with /games/{id});
     * null until it's opened (`/teams/{teamId}/games/{sourceGameId}`).
     */
    gameId: z.string().nullable(),
    sportsDay: z.string(),
    startsAt: z.string(),
    status: gameStatusSchema,
    /** The Team is at home. */
    home: z.boolean(),
    opponent: z.object({
      /** Sportsline's id, when the opponent is known (for its page). */
      id: z.string().nullable(),
      name: z.string(),
      abbreviation: z.string(),
      logoUrl: z.string().nullable(),
      rank: int().nullable(),
    }),
    score: z.object({ team: int(), opponent: int() }),
    /** Finals only; `OTL` is an overtime loss. */
    result: z.enum(['W', 'L', 'T', 'OTL']).nullable(),
  })
  .meta({ id: 'TeamGame' })

export const teamRosterPlayerSchema = z
  .object({
    id: z.string(),
    name: z.string(),
    position: z.string().nullable(),
    headshotUrl: z.string().nullable(),
  })
  .meta({ id: 'TeamRosterPlayer' })

/** The web's Team page read: the Team, its season, its roster. */
export const teamPageSchema = z
  .object({
    team: teamProfileSchema,
    /** The season from the Source, by start time. */
    games: z.array(teamGameSchema),
    /** By position, then name. */
    roster: z.array(teamRosterPlayerSchema),
    /** The Source couldn't be reached: `games` is missing, the rest isn't. */
    scheduleError: z.boolean(),
  })
  .meta({ id: 'TeamPage' })

/** `GET /api/v1/teams/{teamId}`: the Team page plus the Viewer's stake. */
export const teamScreenSchema = teamPageSchema
  .extend({
    /** The Viewer's open Predictions with a Leg on this Team. */
    predictions: z.array(predictionViewSchema),
  })
  .meta({ id: 'TeamScreen' })

/** `GET /api/v1/teams/{teamId}/games/{sourceGameId}` */
export const openedGameSchema = z
  .object({ gameId: z.string() })
  .meta({ id: 'OpenedGame' })

// ─── Standings ─────────────────────────────────────────────────────────────

const placeSchema = z.object({ name: z.string(), rank: int() })

export const standingsTeamSchema = z
  .object({
    /** What the tables' rows name it by. */
    key: z.string(),
    /** Sportsline's id, when known (for its page). */
    teamId: z.string().nullable(),
    name: z.string(),
    /** "Nuggets"; college: "Ohio State". */
    shortName: z.string(),
    abbreviation: z.string(),
    logoUrl: z.string().nullable(),
    colors: z.object({ primary: z.string(), secondary: z.string() }).nullable(),
    /** "24–9", or "23–10–5" in the NHL (overtime losses). */
    record: z.string(),
    /** College: the record within the conference. */
    conferenceRecord: z.string().nullable(),
    /** The NHL's points. */
    points: int().nullable(),
    /** "W3" */
    streak: z.string().nullable(),
    /** A playoff place is certain, or gone. */
    clinched: z.enum(['in', 'out']).nullable(),
    conference: placeSchema.nullable(),
    division: placeSchema.nullable(),
    /** Across the whole League; null for college. */
    overallRank: int().nullable(),
    /** College: the AP Top 25. */
    apRank: int().nullable(),
  })
  .meta({ id: 'StandingsTeam' })

/** `GET /api/v1/standings/{league}` (CONTEXT.md, "Standings") */
export const standingsSchema = z
  .object({
    league: leagueSchema,
    /** "2026-27" */
    season: z.string().nullable(),
    teams: z.array(standingsTeamSchema),
    views: z.array(
      z.object({
        id: z.enum(['conference', 'division', 'overall', 'ranking']),
        label: z.string(),
        tables: z.array(
          z.object({
            name: z.string(),
            rows: z.array(
              z.object({
                key: z.string(),
                rank: int(),
                /** "3.5", or "–" for the leader; null where it isn't counted. */
                gamesBack: z.string().nullable(),
              }),
            ),
            /** Where the playoffs cut off, if the season ended today. */
            cuts: z.array(z.object({ after: int(), label: z.string() })),
          }),
        ),
      }),
    ),
  })
  .meta({ id: 'Standings' })

// ─── Follows search ────────────────────────────────────────────────────────

/** `GET /api/v1/follows/search` and `/follows/teams`: Follows to offer. */
export const followablesSchema = z
  .array(followEntrySchema)
  .meta({ id: 'Followables' })

// ─── Alert levels ──────────────────────────────────────────────────────────

/** How much each source sends (CONTEXT.md, "Alert level"). */
export const alertLevelsSchema = z
  .object({
    /** Scores, Overturns and Finals; Finals only; or nothing. */
    following: z.enum(['scores', 'finals', 'off']),
    /** Key moments (odds swings, Legs, results); plus every score; or nothing. */
    predictions: z.enum(['key', 'scores', 'off']),
    /** Key events for both sides' Starters; the Viewer's own only; or nothing. */
    fantasy: z.enum(['key', 'mine', 'off']),
  })
  .meta({ id: 'AlertLevels' })

/** The iPhone app's Alerts, for the phone asking. */
export const phoneAlertsSchema = z
  .object({
    /** The server can send to this environment (it has an APNs key). */
    available: z.boolean(),
    /** This phone's device token is kept, so Alerts reach it. */
    on: z.boolean(),
  })
  .meta({ id: 'PhoneAlerts' })

/** api/schema/ files for these endpoints, by file name. */
export const ENTITY_SCHEMAS = {
  'play.response': playDetailViewSchema,
  'player.response': playerScreenSchema,
  'player-plays.response': playerPageSchema,
  'player-detail.response': playerDetailSchema,
  'standings.response': standingsSchema,
  'team.response': teamScreenSchema,
  'team-game.response': openedGameSchema,
  'followables.response': followablesSchema,
  'alerts.response': alertLevelsSchema,
  'phone-alerts.response': phoneAlertsSchema,
  'live-activity.response': currentCardSchema,
  'live-activity-phone.response': cardPhoneSchema,
} as const
