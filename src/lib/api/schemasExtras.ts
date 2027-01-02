/**
 * The `/api/v1` contract's extras (docs/api-v1.md): Sharp picks, one
 * Prediction's odds over its life, the Record as the web builds it, and a
 * Fantasy league's race, days, other Matchups, Activity, What-if, History
 * and Who Has?. Kept beside src/lib/api/schemas.ts (whose named types these
 * reuse) and written to api/schema/ beside them (./jsonSchema.ts). Shared, pure: no server
 * imports; client code imports from here with `import type` only.
 *
 * Shapes new with these endpoints are defined here and the app's types for
 * them are `z.output` of these. Older ones (a Matchup's race, History…)
 * keep their interfaces, each checked against its schema both ways below,
 * so neither can drift from the other.
 */

import { z } from 'zod'
import {
  activityPlayerSchema,
  categoryResultSchema,
  espnProfileSchema,
  leagueSchema,
  lineupPlayerSchema,
  matchupViewSchema,
  recordEntrySchema,
  teamRefSchema,
} from './schemas'
import type { sharpPicks } from '@/lib/db/schema'
import type { RacePoint } from '@/lib/fantasy/race'
import type { MatchupDay } from '@/lib/fantasy/matchup'
import type { LeagueActivity } from '@/lib/fantasy/activity'
import type { LeagueWhatIf } from '@/lib/fantasy/whatIfRead'
import type { LeagueHistory } from '@/lib/fantasy/history'
import type { WhoHasOption, WhoHasPlayer } from '@/lib/fantasy/whoHas'
import type { Calibration, PredictionRecord } from '@/lib/kalshi/record'
import { RECORD_RANGES } from '@/lib/kalshi/recordRange'

const int = () => z.number().int()
const sideSchema = z.enum(['yes', 'no'])

// ─── A past Sports Day ──────────────────────────────────────────────────────

/** `POST /api/v1/sports-days/:day/ensure` */
export const ensuredDaySchema = z
  .object({
    /** How many Games the day has now. */
    games: int(),
    /** They were stored just now: their Plays are still on their way. */
    loading: z.boolean(),
  })
  .meta({ id: 'EnsuredDay' })

// ─── Sharp picks (docs/adr/0006) ────────────────────────────────────────────

const pickGradeSchema = z
  .enum(['strong', 'edge', 'thin'])
  .meta({ id: 'SharpGrade' })
const pickFormSchema = z.object({
  /** Points the Teams' recent form leans toward the pick (negative: against). */
  lean: z.number(),
  note: z.string(),
})

/** A combo's leg, as singles are stored (without their own ids). */
const sharpLegSchema = z.object({
  marketTicker: z.string(),
  side: sideSchema,
  title: z.string(),
  gameLabel: z.string(),
  /** Kalshi's title for the leg's Game; absent on older legs. */
  gameTitle: z.string().nullish(),
  league: leagueSchema,
  startsAt: z.string(),
  fair: z.number(),
  price: z.number(),
  /** Absent on legs published before form was read. */
  form: pickFormSchema.nullish(),
  currentPrice: z.number().nullable(),
  closingPrice: z.number().nullable(),
  result: z.enum(['won', 'lost']).nullable(),
})

/** One of a day's Sharp picks: a single, or the day's combo. */
export const sharpPickSchema = z
  .object({
    /** "2026-10-05:1". */
    id: z.string(),
    /** The Sports Day the slate is for. */
    day: z.string(),
    rank: int(),
    kind: z.enum(['single', 'combo']),
    league: leagueSchema.nullable(),
    gameId: z.string().nullable(),
    startsAt: z.string(),
    /** A single's market (null for the combo). */
    marketTicker: z.string().nullable(),
    side: sideSchema.nullable(),
    marketKind: z.enum(['moneyline', 'spread', 'total']).nullable(),
    title: z.string(),
    gameLabel: z.string(),
    /** Kalshi's title for a single's Game ("Indiana vs Nebraska"), for its link. */
    gameTitle: z.string().nullable(),
    /** Fair chance of the pick (the combo's: its legs multiplied). */
    fair: z.number(),
    /** Kalshi's price when published (the combo's: its legs multiplied). */
    price: z.number(),
    fee: z.number(),
    edge: z.number(),
    evPerDollar: z.number(),
    grade: pickGradeSchema,
    /** Each sharp source's chance of the pick. */
    sources: z.array(z.object({ source: z.string(), prob: z.number() })),
    /** The combo's legs (null for a single). */
    legs: z.array(sharpLegSchema).nullable(),
    /** A single: what the Teams' recent form says (null: too few Games). */
    form: pickFormSchema.nullable(),
    /** The combo: the most worth paying for it on Kalshi. */
    worthItUnder: z.number().nullable(),
    /** Re-checked through the day: Kalshi's price now and the edge left. */
    currentPrice: z.number().nullable(),
    currentEdge: z.number().nullable(),
    checkedAt: z.string().nullable(),
    /** Kalshi's price at the start (closing line value is measured on it). */
    closingPrice: z.number().nullable(),
    result: z.enum(['won', 'lost', 'void']).nullable(),
    createdAt: z.string(),
  })
  .meta({ id: 'SharpPick' })

/** `GET /api/v1/sharp`: today's slate, or the latest before it (null: none yet). */
export const sharpSlateSchema = z
  .object({ day: z.string(), picks: z.array(sharpPickSchema) })
  .nullable()
  .meta({ id: 'SharpSlate' })

/** `GET /api/v1/sharp/history`: every pick so far, compactly, newest day first. */
export const sharpHistorySchema = z
  .array(
    sharpPickSchema.pick({
      id: true,
      day: true,
      kind: true,
      grade: true,
      price: true,
      fair: true,
      closingPrice: true,
      result: true,
    }),
  )
  .meta({ id: 'SharpHistory' })

// ─── One Prediction's life, and the Record ──────────────────────────────────

/** A Scoring Play in one of a Prediction's Games: what moved its odds. */
export const predictionMoveSchema = z
  .object({
    at: z.string(),
    /** "Touchdown", "Home run". */
    headline: z.string(),
    description: z.string(),
    /** The scoring team's abbreviation and color, when the play has a side. */
    team: z.string().nullable(),
    color: z.string().nullable(),
  })
  .meta({ id: 'PredictionMove' })

/** The windows a Prediction's odds are read over. */
export const ODDS_WINDOWS = ['life', 'day'] as const

/**
 * One mark of an image a device draws itself, in order, over its
 * background. Lengths are in the image's own pixels.
 */
export const posterMarkSchema = z
  .discriminatedUnion('kind', [
    z.object({
      kind: z.literal('box'),
      x: z.number(),
      y: z.number(),
      width: z.number(),
      height: z.number(),
      /** #rrggbb, or #rrggbbaa. */
      color: z.string(),
      radius: z.number(),
    }),
    z.object({
      kind: z.literal('text'),
      text: z.string(),
      /** Inter, Space Mono (bold) or Doto. */
      face: z.enum(['sans', 'mono', 'dots']),
      weight: z.number(),
      size: z.number(),
      /** Its left edge, or its right edge when it's aligned right. */
      x: z.number(),
      /** Its baseline; with `middle`, the middle of its capitals. */
      y: z.number(),
      middle: z.boolean(),
      align: z.enum(['left', 'right']),
      color: z.string(),
      /** Between letters, in ems. */
      tracking: z.number(),
      /** Drawn smaller, whole, when it would be wider. */
      maxWidth: z.number(),
    }),
  ])
  .meta({ id: 'PosterMark' })

const posterSchema = z
  .object({
    width: int(),
    height: int(),
    background: z.string(),
    marks: z.array(posterMarkSchema),
  })
  .meta({ id: 'Poster' })

/** A Prediction that made money, to share: 1080 by 1350 and 1080 by 1920. */
export const postersSchema = z
  .object({
    post: posterSchema,
    story: posterSchema,
    /** The same with no amount of money on them. */
    hiddenPost: posterSchema,
    hiddenStory: posterSchema,
  })
  .meta({ id: 'Posters' })

/** `GET /api/v1/predictions/{id}`: its odds and the plays that moved them. */
export const predictionDetailSchema = z
  .object({
    /**
     * The Viewer's side's chance (0–1), a point a minute, oldest first:
     * since it was made (`window=life`), or its last 24 hours (`day`). A
     * settled one ends at its result (1 or 0).
     */
    history: z.array(z.object({ at: z.string(), chance: z.number() })),
    /** What they paid per contract: the chance they got in at. */
    entryChance: z.number().nullable(),
    /** At most 60, oldest first, within the window. */
    moves: z.array(predictionMoveSchema),
    /**
     * Its image to share, for the device to draw: one that won, or was
     * cashed out at a profit. Null unless none of it is left and its profit
     * is certain.
     */
    share: postersSchema.nullable().optional(),
  })
  .meta({ id: 'PredictionDetail' })

const nightSideSchema = z.object({
  name: z.string(),
  score: z.number(),
})

/** `GET /api/v1/last-night`: what the last finished Sports Day came to. */
export const lastNightSchema = z
  .object({
    /** The Sports Day it's about (YYYY-MM-DD). */
    sportsDay: z.string(),
    /** Something settled or a Matchup moved: worth a card. */
    eventful: z.boolean(),
    /** The Viewer put its card away, on any device. */
    dismissed: z.boolean(),
    /** When its card goes by itself: today's first Game, or noon Eastern. */
    cardUntil: z.string(),
    /** Null without a Kalshi link. */
    predictions: z
      .object({
        /** The rows' sum; null when one sold isn't priced yet. */
        total: z.number().nullable(),
        won: int(),
        lost: int(),
        staked: z.number(),
        /** The largest first, either way. */
        rows: z.array(
          z.object({
            id: z.string(),
            title: z.string(),
            /** "$10.00 in · 11.7×". */
            note: z.string(),
            /** "Won", "Lost", "Sold" or "Void". */
            outcome: z.string(),
            pnl: z.number(),
          }),
        ),
      })
      .nullable(),
    /** Null without a Fantasy league. Only those whose scores were kept. */
    matchups: z
      .array(
        z.object({
          leagueId: z.string(),
          league: z.string(),
          mine: nightSideSchema,
          opponent: nightSideSchema,
          /** Where the night began; null when that isn't known. */
          was: z.object({ mine: z.number(), opponent: z.number() }).nullable(),
          /** Its score changed; null when that isn't known. */
          moved: z.boolean().nullable(),
          /** Category leagues: scores are categories won. */
          categories: z
            .array(
              z.object({
                label: z.string(),
                mine: z.string(),
                opponent: z.string(),
                leader: z.enum(['mine', 'opponent', 'tie']).nullable(),
              }),
            )
            .nullable(),
        }),
      )
      .nullable(),
    /** The plays that settled Predictions, in the order they came. */
    moments: z.array(
      z.object({
        /** The Timeline item. */
        id: z.string(),
        team: z.string(),
        color: z.string().nullable(),
        /** "Q4 1:12". */
        when: z.string(),
        headline: z.string(),
        /** The Prediction, and what it came to. */
        line: z.string(),
      }),
    ),
  })
  .meta({ id: 'LastNight' })

/** `POST /api/v1/last-night/dismiss`, sent and answered. */
export const lastNightDismissedSchema = z
  .object({ sportsDay: z.string() })
  .meta({ id: 'LastNightDismissed' })

const lineSchema = z.object({
  label: z.string(),
  count: int(),
  staked: z.number(),
  /** Realized: settled Predictions only. */
  pnl: z.number(),
  won: int(),
  lost: int(),
})

/** `GET /api/v1/predictions/:id/links`: a Prediction's pages on Kalshi. */
export const kalshiLinksSchema = z
  .object({
    /** The single's event page (null for a Combo, or when it can't be read). */
    market: z.string().nullable(),
    /** The Viewer's portfolio: where a Combo lives. */
    portfolio: z.string(),
    /** Each Leg's event page, by event ticker. */
    legs: z.record(z.string(), z.string()),
  })
  .meta({ id: 'KalshiLinks' })

/** What the Record shows for a range (src/lib/kalshi/record.ts builds it). */
export const recordSchema = z
  .object({
    totals: lineSchema.extend({
      open: int(),
      openStaked: z.number(),
      settled: int(),
      avgStake: z.number(),
      roi: z.number().nullable(),
      best: recordEntrySchema.nullable(),
      worst: recordEntrySchema.nullable(),
    }),
    streak: z
      .object({ kind: z.enum(['won', 'lost']), length: int() })
      .nullable(),
    longestWin: int(),
    bySport: z.array(lineSchema),
    byMarket: z.array(lineSchema),
    byComboSize: z.array(lineSchema),
    legs: z.object({ won: int(), lost: int(), byMarket: z.array(lineSchema) }),
    /** Combos lost by a single Leg. */
    nearMisses: int(),
    /** The trend: each local day's staked and realized P&L, oldest first. */
    days: z.array(
      z.object({ day: z.string(), staked: z.number(), pnl: z.number() }),
    ),
    /** The patterns worth noticing, in the words the web shows. */
    insights: z.array(
      z.object({
        tone: z.enum(['good', 'bad', 'neutral']),
        text: z.string(),
      }),
    ),
  })
  .meta({ id: 'Record' })

/** "Are you beating the odds?": won-or-lost Predictions by entry chance. */
export const calibrationSchema = z
  .object({
    buckets: z.array(
      z.object({
        /** The bucket's span of entry chances (0–1). */
        from: z.number(),
        to: z.number(),
        /** The average chance they bought in at. */
        implied: z.number(),
        /** How often they won (0–1). */
        actual: z.number(),
        won: int(),
        count: int(),
      }),
    ),
    /** Wins above (or below) what the odds implied, as a share of bets. */
    edge: z.number().nullable(),
    count: int(),
  })
  .meta({ id: 'Calibration' })

/** `GET /api/v1/predictions/record/summary`: the web's Record for a range. */
export const recordSummarySchema = z
  .object({
    linked: z.boolean(),
    range: z.object({
      key: z.enum(RECORD_RANGES),
      /** The instants counted, `from` inclusive and `to` exclusive (null: open). */
      from: z.string().nullable(),
      to: z.string().nullable(),
    }),
    /** The zone the Record's days are drawn in. */
    timeZone: z.string(),
    record: recordSchema,
    calibration: calibrationSchema,
  })
  .meta({ id: 'RecordSummary' })

// ─── Fantasy extras ─────────────────────────────────────────────────────────

/** `GET /api/v1/fantasy/{id}/race`: this period's score, oldest first. */
export const matchupRaceSchema = z
  .array(z.object({ at: z.string(), mine: z.number(), opponent: z.number() }))
  .meta({ id: 'MatchupRace' })

/** `GET /api/v1/fantasy/{id}/day`: one day of a category Matchup (null: none). */
export const matchupDaySchema = z
  .object({
    scoringPeriod: int(),
    categories: z.array(categoryResultSchema),
    mine: z.array(lineupPlayerSchema),
    opponent: z.array(lineupPlayerSchema).nullable(),
  })
  .nullable()
  .meta({ id: 'MatchupDay' })

/**
 * `GET /api/v1/fantasy/{id}/schedule`: the pro Games on each day of the
 * league's Matchup, days to come included.
 */
export const matchupScheduleSchema = z
  .object({
    /** The Teams that play in them, by ESPN's pro team id (`LineupPlayer.proTeamId`). */
    teams: z.array(
      z.object({
        proTeamId: int(),
        /** Ours, once matched. */
        team: teamRefSchema.nullable(),
        abbreviation: z.string(),
      }),
    ),
    /** One for each of `Matchup.days`; football's only one is its week. */
    days: z.array(
      z.object({
        scoringPeriod: int(),
        /** The Sports Day it is; null for a football week. */
        sportsDay: z.string().nullable(),
        games: z.array(
          z.object({
            /** ESPN's id. */
            id: z.string(),
            startsAt: z.string(),
            /** The day is known, the time isn't. */
            tbd: z.boolean(),
            away: int(),
            home: int(),
          }),
        ),
      }),
    ),
    /**
     * Basketball category leagues: each rostered Player's season averages
     * (`LineupPlayer.dayStats`'s stat ids), by ESPN's player id. Null
     * elsewhere, or when they couldn't be read.
     */
    averages: z.record(z.string(), z.record(z.string(), z.number())).nullable(),
  })
  .meta({ id: 'MatchupSchedule' })

const activityTeamSchema = z.object({
  teamId: int(),
  name: z.string(),
  abbrev: z.string(),
})

/** `GET /api/v1/fantasy/{id}/activity`: the league's latest moves. */
export const leagueActivitySchema = z
  .object({
    teams: z.array(activityTeamSchema),
    /** Newest first. */
    entries: z.array(
      z.object({
        id: z.string(),
        kind: z.enum(['add', 'drop', 'add_drop', 'waiver', 'trade']),
        /** When it went through. */
        at: z.string(),
        /** The team that moved, first; every side of a trade. */
        teamIds: z.array(int()),
        items: z.array(
          z.object({
            action: z.enum(['add', 'drop']),
            player: activityPlayerSchema,
            /** The team it left (a drop, a trade). */
            fromTeamId: int().nullable(),
            /** The team it joined (an add, a trade). */
            toTeamId: int().nullable(),
          }),
        ),
        /** A waiver claim's winning bid (FAAB), when the league bids. */
        bid: int().nullable(),
        /** Competing claims for the same Player, highest bid first. */
        claims: z
          .array(
            z.object({
              teamId: int(),
              bid: int().nullable(),
              won: z.boolean(),
            }),
          )
          .optional(),
      }),
    ),
  })
  .meta({ id: 'LeagueActivity' })

/** `GET /api/v1/fantasy/{id}/what-if`: standings had each started its best. */
export const whatIfSchema = z
  .object({
    rows: z.array(
      z.object({
        teamId: int(),
        name: z.string(),
        abbrev: z.string(),
        wins: int(),
        losses: int(),
        ties: int(),
        whatIfWins: int(),
        whatIfLosses: int(),
        whatIfTies: int(),
        /** Points left on the bench, all season. */
        benchLeft: z.number(),
        /** Losses a best lineup would have won. */
        flips: int(),
        /** …that one swap would have won. */
        oneMoveFlips: int(),
        weeks: int(),
      }),
    ),
    /** The finished weeks counted. */
    weeks: int(),
  })
  .nullable()
  .meta({ id: 'WhatIf' })

const bracketSchema = z.enum(['regular', 'playoff', 'consolation'])
const placeNameSchema = z.object({ team: z.string(), manager: z.string() })
const scoreRecordSchema = z.object({
  season: int(),
  period: int(),
  bracket: bracketSchema,
  team: z.string(),
  manager: z.string(),
  score: z.number(),
  opponent: z.string(),
  opponentManager: z.string(),
  opponentScore: z.number(),
})

/** `GET /api/v1/fantasy/{id}/history`: every season the provider keeps. */
export const leagueHistorySchema = z
  .object({
    /** Seasons counted, newest first. */
    seasons: z.array(int()),
    champions: z.array(
      z.object({
        season: int(),
        /** Still being played: no champion yet. */
        complete: z.boolean(),
        champion: placeNameSchema.nullable(),
        runnerUp: placeNameSchema.nullable(),
        /** The Viewer won it. */
        mine: z.boolean(),
      }),
    ),
    managers: z.array(
      z.object({
        id: z.string(),
        name: z.string(),
        seasons: int(),
        wins: int(),
        losses: int(),
        ties: int(),
        playoffWins: int(),
        playoffLosses: int(),
        playoffs: int(),
        titles: int(),
        /** Lost in the final. */
        finals: int(),
        mine: z.boolean(),
      }),
    ),
    /** The Viewer's head-to-head; empty when they aren't known. */
    rivals: z.array(
      z.object({
        id: z.string(),
        name: z.string(),
        wins: int(),
        losses: int(),
        ties: int(),
        playoffWins: int(),
        playoffLosses: int(),
        last: z.object({
          season: int(),
          period: int(),
          bracket: bracketSchema,
          points: z.boolean(),
          mine: z.number(),
          theirs: z.number(),
        }),
      }),
    ),
    /** Null when no season was a points league. */
    records: z
      .object({
        highest: scoreRecordSchema,
        lowest: scoreRecordSchema,
        blowout: scoreRecordSchema,
        closest: scoreRecordSchema,
      })
      .nullable(),
    /** Seasons the provider listed but wouldn't answer for. */
    missing: z.array(int()),
  })
  .nullable()
  .meta({ id: 'LeagueHistory' })

/** The Viewer's Who Has? guesses: right of answered. */
export const whoHasRecordSchema = z
  .object({ right: int(), answered: int() })
  .meta({ id: 'WhoHasRecord' })

/** A Who Has? encounter as it's offered: the Player and four teams. */
export const whoHasViewSchema = z
  .object({
    id: z.string(),
    sport: z.enum(['football', 'basketball', 'baseball']),
    leagueName: z.string(),
    player: activityPlayerSchema,
    status: z.string(),
    options: z.array(z.object({ teamId: int(), name: z.string() })),
  })
  .meta({ id: 'WhoHasEncounter' })

/** `GET /api/v1/who-has`: an encounter to offer now (null: none). */
export const whoHasSchema = z
  .object({
    encounter: whoHasViewSchema.nullable(),
    record: whoHasRecordSchema,
  })
  .meta({ id: 'WhoHas' })

/** `POST /api/v1/who-has/{id}/answer`: who has the Player, and the record. */
export const whoHasAnswerSchema = z
  .object({ ownerTeamId: int(), record: whoHasRecordSchema })
  .meta({ id: 'WhoHasAnswer' })

/** `POST /api/v1/predictions/change-display`, sent and answered. */
export const changeDisplaySchema = z
  .object({ changeDisplay: z.enum(['dollars', 'percent']) })
  .meta({ id: 'ChangeDisplay' })

/** `POST /api/v1/fantasy/leagues`: every league's settings, in order. */
export const fantasyLeagueSettingsSchema = z
  .array(
    z.object({
      id: z.string(),
      enabled: z.boolean(),
      whoHasEnabled: z.boolean(),
    }),
  )
  .meta({ id: 'FantasyLeagueSettings' })

/**
 * How a connection stands. `reconnect`: only the Viewer can put it right,
 * by connecting again. `trouble`: the service isn't answering; it's tried
 * again by itself.
 */
const connectionStateSchema = z
  .enum(['ok', 'reconnect', 'trouble'])
  .meta({ id: 'ConnectionState' })

/**
 * `GET /api/v1/connections`, and every POST under it that finishes: the
 * Viewer's Kalshi, ESPN and Sleeper, null where not connected.
 */
export const connectionsSchema = z
  .object({
    kalshi: z
      .object({
        state: connectionStateSchema,
        syncedAt: z.string().nullable(),
        /** By Kalshi's own sign-in, or with a read-only key. */
        way: z.enum(['sign-in', 'key']),
        /** There's also a separate key that can sell (docs/adr/0008). */
        tradeKey: z.boolean(),
      })
      .nullable(),
    espn: z
      .object({
        state: connectionStateSchema,
        syncedAt: z.string().nullable(),
        /** Roster moves are switched on (docs/adr/0010). */
        movesEnabled: z.boolean(),
        /** How the last look for leagues went, as in `/fantasy`. */
        profile: espnProfileSchema.nullable(),
      })
      .nullable(),
    sleeper: z
      .object({
        state: connectionStateSchema,
        syncedAt: z.string().nullable(),
        username: z.string(),
      })
      .nullable(),
    /** Every league found, on or off (`POST /fantasy/leagues` switches). */
    leagues: z.array(
      z.object({
        id: z.string(),
        provider: z.enum(['espn', 'sleeper']),
        sport: z.enum(['football', 'basketball', 'baseball']),
        name: z.string(),
        teamName: z.string().nullable(),
        enabled: z.boolean(),
      }),
    ),
    /** `POST /connections/leagues` adds one by its link. */
    addsLeagues: z.literal(true),
    /** Signing in to ESPN again keeps its leagues, and can't lose them. */
    reconnects: z.literal(true),
    /** The ways to connect Kalshi here, best first. */
    kalshiWays: z.array(z.enum(['sign-in', 'key'])),
  })
  .meta({ id: 'Connections' })

/** `POST /api/v1/connections/kalshi/sign-in`: the page to open. */
export const kalshiSignInSchema = z
  .object({ url: z.string() })
  .meta({ id: 'KalshiSignIn' })

/** `POST /api/v1/connections/kalshi/key`: what to paste into Kalshi. */
export const kalshiPublicKeySchema = z
  .object({ publicKey: z.string() })
  .meta({ id: 'KalshiPublicKey' })

/** Everything these add to api/schema/, by file name. */
export const API_EXTRA_SCHEMAS = {
  'sports-day.response': ensuredDaySchema,
  'sharp.response': sharpSlateSchema,
  'sharp-history.response': sharpHistorySchema,
  'prediction-detail.response': predictionDetailSchema,
  'prediction-record-summary.response': recordSummarySchema,
  'prediction-links.response': kalshiLinksSchema,
  'last-night.response': lastNightSchema,
  'last-night-dismiss.response': lastNightDismissedSchema,
  'fantasy-race.response': matchupRaceSchema,
  'fantasy-day.response': matchupDaySchema,
  'fantasy-schedule.response': matchupScheduleSchema,
  'fantasy-matchup.response': matchupViewSchema,
  'fantasy-activity.response': leagueActivitySchema,
  'fantasy-what-if.response': whatIfSchema,
  'fantasy-history.response': leagueHistorySchema,
  'who-has.response': whoHasSchema,
  'who-has-answer.response': whoHasAnswerSchema,
  'change-display.response': changeDisplaySchema,
  'fantasy-leagues.response': fantasyLeagueSettingsSchema,
  'connections.response': connectionsSchema,
  'kalshi-sign-in.response': kalshiSignInSchema,
  'kalshi-key.response': kalshiPublicKeySchema,
} as const

// The shapes with another source, checked against it both ways: a pick is
// its D1 row; the rest are the Fantasy and Record modules' own interfaces.
type Same<TLeft, TRight> = [TLeft] extends [TRight]
  ? [TRight] extends [TLeft]
    ? true
    : false
  : false
function same<T extends true>(): T | undefined {
  return undefined
}
type Out<T extends z.ZodType> = z.output<T>
same<Same<Out<typeof sharpPickSchema>, typeof sharpPicks.$inferSelect>>()
same<Same<Out<typeof matchupRaceSchema>, Array<RacePoint>>>()
same<Same<Out<typeof matchupDaySchema>, MatchupDay | null>>()
same<Same<Out<typeof leagueActivitySchema>, LeagueActivity>>()
same<Same<Out<typeof whatIfSchema>, LeagueWhatIf | null>>()
same<Same<Out<typeof leagueHistorySchema>, LeagueHistory | null>>()
same<Same<Out<typeof whoHasViewSchema>['player'], WhoHasPlayer>>()
same<Same<Out<typeof whoHasViewSchema>['options'][number], WhoHasOption>>()
same<Same<Out<typeof recordSchema>, PredictionRecord>>()
same<Same<Out<typeof calibrationSchema>, Calibration>>()
