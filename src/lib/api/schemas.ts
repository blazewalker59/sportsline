/**
 * The `/api/v1` contract (docs/adr/0013, docs/api-v1.md): zod schemas for
 * what each endpoint answers and what `/live` sends. They are the single
 * source of these shapes: the web app's types for them (TimelineItem,
 * GameSummary, PredictionView, MatchupView…) are `z.output` of the schemas
 * here, re-exported under their old names from their own modules.
 * `bun scripts/export-api-schema.ts` writes these as JSON Schema to
 * api/schema/ for the native client. Inputs are the handlers' own schemas
 * (src/lib/timeline/read.ts, src/lib/games/read.ts), reused as they are.
 *
 * Shared, pure: no server imports. Client code imports from here with
 * `import type` only, so zod's classic API stays out of the browser bundle.
 */

import { z } from 'zod'
import type { tradeProposals } from '@/lib/db/schema'
import { CONFERENCES } from '@/lib/model/leagues'
import { LEAGUES, REVISED_FACTS, SIGNIFICANCES } from '@/lib/model/types'
import { REACTIONS } from '@/lib/reactions/model'

/** A whole number: `integer` in the JSON Schema. */
const int = () => z.number().int()

export const leagueSchema = z.enum(LEAGUES).meta({ id: 'League' })

const sideSchema = z.enum(['away', 'home']).meta({ id: 'Side' })

const scoreSchema = z.object({ away: int(), home: int() }).meta({ id: 'Score' })

/** How a Team is shown wherever it appears: logo plus abbreviation. */
export const teamRefSchema = z
  .object({
    id: z.string(),
    abbreviation: z.string(),
    logoUrl: z.string().nullable(),
    /** Primary/secondary brand colors, when known. */
    colors: z.object({ primary: z.string(), secondary: z.string() }).nullish(),
    /** College football: AP Top 25 rank at this Game, if ranked. */
    rank: int().nullish(),
    /** College football: major conference at this Game, if any. */
    conference: z.enum(CONFERENCES).nullish(),
  })
  .meta({ id: 'TeamRef' })

const namedTeamSchema = teamRefSchema
  .extend({ name: z.string() })
  .meta({ id: 'NamedTeamRef' })

// ─── League-specific payloads ──────────────────────────────────────────────
// Play Detail and a Game's Situation, by League: each carries its `league`
// (the discriminator, set as the item leaves the server), then what that
// League's adapter records. Fields are optional because rows stored by an
// older adapter may lack ones added since; unknown fields may appear.

const leagueField = <TLeague extends (typeof LEAGUES)[number]>(l: TLeague) =>
  z.literal(l)

/** Players credited by a Play without being named in it (Sportsline ids). */
const creditsSchema = z
  .array(z.object({ id: z.string(), credit: z.string() }))
  .optional()

/** Who's on each base (names), before or after a plate appearance. */
const basesSchema = z.object({
  first: z.string().nullable(),
  second: z.string().nullable(),
  third: z.string().nullable(),
})

const pitchSchema = z.object({
  number: int().nullable(),
  type: z.string().nullable(),
  typeCode: z.string().nullable(),
  mph: z.number().nullable(),
  call: z.string().nullable(),
  isStrike: z.boolean(),
  isBall: z.boolean(),
  isInPlay: z.boolean(),
  /** Where it crossed the plate (feet from the middle; height in feet). */
  px: z.number().nullable(),
  pz: z.number().nullable(),
  zone: int().nullable(),
  zoneTop: z.number().nullable(),
  zoneBottom: z.number().nullable(),
  /** The count after it. */
  balls: int().nullable(),
  strikes: int().nullable(),
})

const mlbPlayDetailSchema = z
  .object({
    league: leagueField('mlb'),
    /** MLB's event name ("Home Run", "Stolen Base 2B"). */
    event: z.string().nullish(),
    rbi: int().optional(),
    outs: int().nullish(),
    batSide: z.string().nullish(),
    pitchHand: z.string().nullish(),
    menOnBase: z.string().nullish(),
    reviewed: z.boolean().optional(),
    basesBefore: basesSchema.optional(),
    basesAfter: basesSchema.optional(),
    pitches: z.array(pitchSchema).optional(),
    hit: z
      .object({
        exitVelocity: z.number().nullable(),
        launchAngle: z.number().nullable(),
        distance: z.number().nullable(),
        trajectory: z.string().nullable(),
      })
      .nullish(),
    credits: creditsSchema,
  })
  .meta({ id: 'MlbPlayDetail' })

const basketballPlayDetail = {
  /** ESPN's play type ("Jump Shot", "Free Throw - 1 of 2"). */
  type: z.string().optional(),
  points: int().optional(),
  shot: z.boolean().optional(),
  /** Where on the court (ESPN's coordinates), when given. */
  x: z.number().nullish(),
  y: z.number().nullish(),
  credits: creditsSchema,
}

const footballPlayDetail = {
  /** ESPN's play type ("Pass Reception", "Rushing Touchdown"). */
  type: z.string().optional(),
  yards: int().nullish(),
  /** Down and distance before and after ("1st & 10 at KC 25"). */
  before: z.string().nullish(),
  after: z.string().nullish(),
  down: int().nullish(),
  distance: int().nullish(),
  isPenalty: z.boolean().optional(),
  isTurnover: z.boolean().optional(),
  drive: z
    .object({
      number: int(),
      description: z.string().nullable(),
      result: z.string().nullable(),
    })
    .nullish(),
  credits: creditsSchema,
}

const nhlPlayDetailSchema = z
  .object({
    league: leagueField('nhl'),
    shotType: z.string().nullish(),
    /** "power play", "shorthanded", "empty net", or null at even strength. */
    strength: z.string().nullish(),
    zone: z.string().nullish(),
    x: z.number().nullish(),
    y: z.number().nullish(),
    reason: z.string().nullish(),
    penalty: z
      .object({ infraction: z.string(), minutes: int().nullable() })
      .nullish(),
    shotsOnGoal: z.object({ away: int(), home: int() }).nullish(),
    credits: creditsSchema,
  })
  .meta({ id: 'NhlPlayDetail' })

/**
 * A Play's League-specific detail, by `league` (null for Game Milestones).
 */
export const playDetailSchema = z
  .discriminatedUnion('league', [
    mlbPlayDetailSchema,
    z
      .object({ league: leagueField('nba'), ...basketballPlayDetail })
      .meta({ id: 'NbaPlayDetail' }),
    z
      .object({ league: leagueField('cbb'), ...basketballPlayDetail })
      .meta({ id: 'CbbPlayDetail' }),
    z
      .object({ league: leagueField('nfl'), ...footballPlayDetail })
      .meta({ id: 'NflPlayDetail' }),
    z
      .object({ league: leagueField('cfb'), ...footballPlayDetail })
      .meta({ id: 'CfbPlayDetail' }),
    nhlPlayDetailSchema,
  ])
  .meta({ id: 'PlayDetail' })

const basketballSituation = {
  /** The Players on the court (Sportsline ids); absent at halftime. */
  onCourt: z.array(z.string()).optional(),
}
const footballSituation = {
  /** "3rd & 4 at KC 38". */
  downDistance: z.string().nullish(),
  /** The abbreviation of the team with the ball. */
  possession: z.string().nullish(),
}

/** A live Game's League-specific Situation, by `league`. */
export const situationDetailSchema = z
  .discriminatedUnion('league', [
    z
      .object({
        league: leagueField('mlb'),
        outs: int().optional(),
        balls: int().optional(),
        strikes: int().optional(),
        onFirst: z.boolean().optional(),
        onSecond: z.boolean().optional(),
        onThird: z.boolean().optional(),
        batter: z.string().nullish(),
        pitcher: z.string().nullish(),
      })
      .meta({ id: 'MlbSituation' }),
    z
      .object({ league: leagueField('nba'), ...basketballSituation })
      .meta({ id: 'NbaSituation' }),
    z
      .object({ league: leagueField('cbb'), ...basketballSituation })
      .meta({ id: 'CbbSituation' }),
    z
      .object({ league: leagueField('nfl'), ...footballSituation })
      .meta({ id: 'NflSituation' }),
    z
      .object({ league: leagueField('cfb'), ...footballSituation })
      .meta({ id: 'CfbSituation' }),
    z
      .object({
        league: leagueField('nhl'),
        /** "BOS power play (5 on 4)", "TOR goalie pulled", "5 on 5". */
        strength: z.string().nullish(),
        intermission: z.boolean().optional(),
      })
      .meta({ id: 'NhlSituation' }),
  ])
  .meta({ id: 'SituationDetail' })

export const progressSchema = z
  .object({
    /** A count, or for a spread the team's lead (negative when behind). */
    current: z.number(),
    /** The value that wins: "300" for 300+, "3" for over 2.5 points. */
    target: z.number(),
    /** What's counted: "rec yds", "pts". */
    label: z.string(),
    /** A spread's margin rather than a count. */
    margin: z.boolean().optional(),
  })
  .meta({ id: 'Progress' })

// ─── Stakes (CONTEXT.md): what the Viewer has riding on a play or Game ─────
// Computed on the server by src/lib/timeline/stakes.ts, from the Viewer's
// Fantasy Matchups and open Predictions as they stand when it's read, so
// no client repeats the rule (docs/adr/0013, "Stakes on the server").

/** Whose Fantasy Starter a play named. */
export const fantasySideSchema = z
  .enum(['mine', 'opponent'])
  .meta({ id: 'FantasySide' })

/** One of the Viewer's open Predictions' pending Legs on a Player a play names. */
export const legStakeSchema = z
  .object({
    prediction: z.object({
      id: z.string(),
      title: z.string(),
      kind: z.enum(['single', 'combo']),
    }),
    leg: z.object({
      title: z.string(),
      playerName: z.string().nullable(),
      /** Its count as the play was read (212 of 300 rec yds). */
      progress: progressSchema.nullable(),
      status: z.enum(['pending', 'won', 'lost']),
    }),
  })
  .meta({ id: 'LegStake' })

/** What a play did for the Viewer. */
export const itemStakesSchema = z
  .object({
    /**
     * "Mine": it named one of the Viewer's own Starters, or a
     * Player one of their pending Legs is on.
     */
    affectsMe: z.boolean(),
    /**
     * Whose Starters it named, by surname ("Brunson"), each once: the
     * Viewer's own when it named any (★ Your starter), else their
     * opponents'. Null when it named none (and for Milestones).
     */
    fantasy: z
      .object({ side: fantasySideSchema, names: z.array(z.string()) })
      .nullable(),
    /** The Legs it moved, in the Predictions screen's order. */
    legs: z.array(legStakeSchema),
  })
  .meta({ id: 'ItemStakes' })

/** What the Viewer has riding on a Game, for its tile's marks. */
export const gameStakeSchema = z
  .enum(['following', 'prediction', 'fantasy'])
  .meta({ id: 'GameStake' })

export const timelinePlayerSchema = z.object({
  id: z.string(),
  name: z.string(),
  role: z.string(),
})

export const reactionSchema = z.enum(REACTIONS).meta({ id: 'Reaction' })

/** An item's Reactions as one Viewer sees them (CONTEXT.md, "Reaction"). */
export const itemReactionsSchema = z
  .object({
    /** Count per emoji, most first; emojis no one chose are left out. */
    counts: z.array(z.object({ emoji: reactionSchema, count: int() })),
    /** This Viewer's own Reaction, if any. */
    mine: reactionSchema.nullable(),
  })
  .meta({ id: 'ItemReactions' })

export const timelineItemSchema = z
  .object({
    id: z.string(),
    gameId: z.string(),
    league: leagueSchema,
    sportsDay: z.string(),
    /** `overturn` is the news item surfaced when a Play is Overturned. */
    kind: z.enum(['play', 'milestone', 'overturn']),
    /** The team whose action this Play is (null for Milestones and neutral Plays). */
    side: sideSchema.nullable(),
    sequence: int(),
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
    /** `overturned` Plays stay visible, struck through. */
    status: z.enum(['active', 'overturned']),
    /** Set once a Revision has changed this item's facts. */
    revisedAt: z.string().nullable(),
    /**
     * What a Revision changed that's worth a mark: the Play's points, its
     * result or type, its yards, or who made it. Empty when it changed
     * nothing that matters (a tackler or assist added, wording, the clock)
     * or changed back. Absent from servers from before it; ignore values
     * you don't know.
     */
    revisedFacts: z.array(z.enum(REVISED_FACTS)).optional(),
    /** For an `overturn` item, the Play it overturns. */
    overturnOf: z.string().nullable(),
    players: z.array(timelinePlayerSchema),
    /** The Play's League-specific detail (null for Game Milestones). */
    detail: playDetailSchema.nullable(),
    /**
     * The big line the web shows on the item's card: a Scoring Play's or
     * Overturn's ("Touchdown", "Power-play goal", "Overturned"), a Notable
     * Play's short lead ("Sack", "36 yards"), else null. The web's own
     * itemHeadline (src/lib/timeline/chat.ts), computed on the server.
     */
    headline: z.string().nullable(),
    /**
     * A Scoring Play's short "who did what" ("Mahomes → Kelce · 23 yds"),
     * as the web's card shows it under the headline, else null.
     */
    summary: z.string().nullable(),
    /**
     * Its Reactions, on a `/timeline` page and Game Detail. Absent where
     * not read (a `/live` or `/timeline/changes` upsert, `/reactions`, the
     * entity screens' `/plays`, `/players`, `/teams`): keep the one you have.
     */
    reactions: itemReactionsSchema.optional(),
    /**
     * What it did for this Viewer, or null when nothing. On a `/timeline`
     * page, a `/timeline/changes` upsert and `/timeline/stakes`; absent
     * where not read for a Viewer (a `/live` upsert: ask
     * `/timeline/stakes?items=` for a new item, keep the one you have for
     * a revised one).
     */
    stakes: itemStakesSchema.nullish(),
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
    /** A live Game's Situation (null otherwise). */
    situation: z
      .object({ segmentLabel: z.string(), detail: situationDetailSchema })
      .nullable(),
    /**
     * What this Viewer has riding on it (Following, a Prediction's Leg, a
     * Fantasy Starter's team), in that order. On `/games` and
     * `/timeline/changes`; absent where not read for a Viewer (a `/live`
     * frame: keep the one you have).
     */
    stakes: z.array(gameStakeSchema).optional(),
  })
  .meta({ id: 'GameSummary' })

/** One team total for both sides, as shown ("9-18", "31:20", "463"). */
export const teamStatSchema = z.object({
  label: z.string(),
  away: z.string(),
  home: z.string(),
  /**
   * How the two compare: as numbers (the default), as made of attempted
   * ("9-18" → 50%), by the first figure ("8-78" penalties → 8), or as a
   * clock ("31:20" possession).
   */
  compare: z.enum(['rate', 'first', 'clock']).optional(),
  /** Fewer is better (turnovers, penalties). */
  lower: z.boolean().optional(),
})

/**
 * A box score as stored: a linescore by segment plus stat tables per side,
 * players by Sportsline id (null if never resolved).
 */
export const gameBoxSchema = z
  .object({
    linescore: z.object({
      segments: z.array(z.string()),
      away: z.array(int().nullable()),
      home: z.array(int().nullable()),
      totalColumns: z.array(z.string()),
      awayTotals: z.array(int()),
      homeTotals: z.array(int()),
    }),
    tables: z.array(
      z.object({
        side: sideSchema,
        title: z.string(),
        columns: z.array(z.string()),
        rows: z.array(
          z.object({
            player: z.object({ id: z.string().nullable(), name: z.string() }),
            /** e.g. position. */
            note: z.string().nullable(),
            /** Entered the Game as a substitute. */
            sub: z.boolean(),
            values: z.array(z.union([z.string(), z.number()])),
          }),
        ),
      }),
    ),
    /**
     * The teams' totals side by side (Total yards, Rebounds, Hits), as the
     * Source counts them. Absent from boxes stored before the Source gave
     * them; lib/games/teamStats derives what it can from the tables then.
     */
    teamStats: z.array(teamStatSchema).optional(),
  })
  .meta({ id: 'GameBox' })

/**
 * What a Scope needs before it shows anything: Follows, a Kalshi link, a
 * Fantasy link, or (linked) a Matchup.
 */
export const scopeSetupSchema = z
  .enum(['following', 'predictions', 'fantasy', 'fantasy-matchups'])
  .meta({ id: 'ScopeSetup' })

/** `GET /api/v1/timeline` */
export const timelinePageSchema = z
  .object({
    sportsDay: z.string(),
    items: z.array(timelineItemSchema),
    /** Pass as `before` for the next page; null at the end. */
    nextBefore: z.string().nullable(),
    /**
     * The Follows this page was read with (`league:nfl,team:tm_x,…`): a
     * Scope's, as the server resolved it. A client applying `/live` frames
     * keeps the upserts these cover.
     */
    follows: z.string(),
    /** The Scope asked for (`league:nfl`…), or null when read by `follows`. */
    scope: z.string().nullable(),
    /** What the Scope needs before it shows anything (no items until then). */
    setup: scopeSetupSchema.nullable(),
    /**
     * The catch-up cursor as this page was read: everything up to it is in
     * the page. Ask `/api/v1/timeline/changes?since=` it once `/live` is
     * connected, to fill the gap between reading and connecting.
     */
    cursor: int(),
    /**
     * The Viewer has a Fantasy Starter (either side) or a pending Leg on a
     * Player: "Mine" has something to keep.
     */
    hasStakes: z.boolean().optional(),
    /**
     * They have anything `/outlook` could speak of: the above, or an open
     * Prediction on a Game (a team to win names no Player).
     */
    hasOutlook: z.boolean().optional(),
  })
  .meta({ id: 'TimelinePage' })

/**
 * `GET /api/v1/timeline/stakes?items=`: what these items did for the
 * Viewer, for `/live` upserts (which carry no Viewer's stakes). Items not
 * found are left out.
 */
export const timelineStakesSchema = z
  .object({
    hasStakes: z.boolean(),
    items: z.array(
      z.object({ id: z.string(), stakes: itemStakesSchema.nullable() }),
    ),
  })
  .meta({ id: 'TimelineStakes' })

/** A tab of the main navigation (`GET /api/v1/timeline/scopes`). */
const scopeTabSchema = z.enum(['following', 'all', 'predictions', 'fantasy'])

/**
 * `GET /api/v1/timeline/scopes`: the Viewer's Timeline tabs, in the nav's order,
 * and the League row under All. Each `scope` is what `/timeline?scope=`
 * takes.
 */
export const scopesSchema = z
  .object({
    /** Where the Timeline opens: Following for a Viewer who follows anything. */
    default: z.enum(['following', 'all']),
    tabs: z.array(
      z.object({
        tab: scopeTabSchema,
        scope: scopeTabSchema,
        label: z.string(),
        /** What it needs before it shows anything, or null. */
        setup: scopeSetupSchema.nullable(),
      }),
    ),
    /** The Viewer's order, hidden Leagues left out. */
    leagues: z.array(
      z.object({
        scope: z.string(),
        league: leagueSchema,
        label: z.string(),
      }),
    ),
  })
  .meta({ id: 'TimelineScopes' })

/** `GET /api/v1/games` */
export const gamesSchema = z.array(gameSummarySchema).meta({ id: 'Games' })

/** `GET /api/v1/games/lines` */
export const gameLinesSchema = z
  .object({
    /** Only Games with Plays, in the order asked for. */
    games: z.array(
      z.object({
        gameId: z.string(),
        /** `[sequence, segmentLabel, away, home, plays]`, in Game order. */
        scores: z.array(
          z.tuple([z.number(), z.string(), z.number(), z.number(), z.number()]),
        ),
      }),
    ),
  })
  .meta({ id: 'GameLines' })

const previewSideSchema = z.object({
  record: z.string().nullable(),
  /** Their record at home, or on the road, as they'll play this one. */
  venueRecord: z.string().nullable(),
  /** Their last five, oldest first. */
  form: z.array(
    z.object({ result: z.enum(['W', 'L', 'T']), text: z.string() }),
  ),
  injuries: z.array(
    z.object({
      name: z.string(),
      position: z.string().nullable(),
      status: z.string(),
    }),
  ),
})
const previewLeaderSchema = z.object({
  playerId: z.string().nullable(),
  name: z.string(),
  headshotUrl: z.string().nullable(),
  value: z.string(),
})

/** What's known before a Game starts (CONTEXT.md, "Game Preview"). */
export const gamePreviewSchema = z
  .object({
    venue: z.string().nullable(),
    channels: z.array(z.string()),
    line: z.string().nullable(),
    overUnder: z.number().nullable(),
    /** The home side's chance to win (0–1). */
    homeChance: z.number().nullable(),
    series: z.string().nullable(),
    away: previewSideSchema,
    home: previewSideSchema,
    leaders: z.array(
      z.object({
        label: z.string(),
        away: previewLeaderSchema.nullable(),
        home: previewLeaderSchema.nullable(),
      }),
    ),
  })
  .meta({ id: 'GamePreview' })

const kalshiSideSchema = z.object({
  /** The points this side gives (−) or gets (+). */
  line: z.number(),
  price: z.number(),
})

/** A Game on Kalshi: prices are what a contract costs to buy (0–1). */
export const gameKalshiSchema = z
  .object({
    url: z.string(),
    winner: z.object({ away: z.number(), home: z.number() }).nullable(),
    spread: z
      .object({ away: kalshiSideSchema, home: kalshiSideSchema })
      .nullable(),
    total: z
      .object({ line: z.number(), over: z.number(), under: z.number() })
      .nullable(),
  })
  .meta({ id: 'GameKalshi' })

/** `GET /api/v1/games/:gameId` */
export const gameDetailSchema = z
  .object({
    game: gameSummarySchema,
    box: gameBoxSchema.nullable(),
    /** Every Play and Game Milestone, in Game order. */
    items: z.array(timelineItemSchema),
    /** Before it starts, when there's one to show. */
    preview: gamePreviewSchema.optional(),
    /** Until it's over, when Kalshi has it. */
    kalshi: gameKalshiSchema.optional(),
  })
  .meta({ id: 'GameDetail' })

/** A Follow a Viewer can save (CONTEXT.md, "Follow"). */
export const viewerFollowSchema = z
  .discriminatedUnion('kind', [
    z.object({ kind: z.literal('league'), league: leagueSchema }),
    z.object({ kind: z.literal('team'), teamId: z.string() }),
    z.object({ kind: z.literal('player'), playerId: z.string() }),
  ])
  .meta({ id: 'ViewerFollow' })

export const viewerProfileSchema = z
  .object({
    id: z.string(),
    name: z.string(),
    image: z.string().nullable(),
    email: z.string(),
  })
  .meta({ id: 'ViewerProfile' })

/** A Follow with what the UI needs to show it. */
export const followEntrySchema = z
  .object({
    follow: viewerFollowSchema,
    label: z.string(),
    detail: z.string().nullable(),
    league: leagueSchema,
    /** The Team's logo, or a Player's current Team's. */
    logoUrl: z.string().nullable(),
    /** A Player's headshot, when the roster sync has one. */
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
    /** occurredAt of the newest item the Viewer had seen, if any. */
    readAt: z.string().nullable(),
    /** League order on the Scope row, and which Leagues are hidden. */
    leagues: leagueSettingsSchema,
    /** Kalshi prices as cents or as a payout multiplier. */
    priceDisplay: z.enum(['cents', 'multiplier']).optional(),
    /** The first-run Follow picker is behind them (finished, skipped or moot). */
    firstRunDone: z.boolean().optional(),
  })
  .meta({ id: 'Me' })

/** `POST /api/v1/price-display`'s answer: what was saved. */
export const priceDisplaySchema = z
  .object({ priceDisplay: z.enum(['cents', 'multiplier']) })
  .meta({ id: 'PriceDisplaySetting' })

/**
 * What a token may do. `read` always. An Agent's `trade` lets it propose
 * Kalshi orders over /mcp (docs/adr/0008). A device's scopes are what its
 * Mac app may do over /api/v1 (docs/adr/0013, "Actions from native"):
 * `account` (Follows, Reactions, Read Marker, League order), `trade`
 * (cash out, approving Agents' trades) and `roster` (ESPN roster moves).
 */
export const tokenScopeSchema = z.enum(['read', 'account', 'trade', 'roster'])

/**
 * `GET /api/v1/viewer`: who the Viewer is and what every client shows the
 * same way: their Follows, Read Marker, League row, how prices read, and
 * their Timeline tabs. (`/me` is the web's ViewerState, with its own
 * preferences; deprecated for other clients.)
 */
export const viewerSchema = z
  .object({
    viewer: viewerProfileSchema,
    follows: z.array(followEntrySchema),
    /** occurredAt of the newest item the Viewer had seen, if any. */
    readAt: z.string().nullable(),
    /** League order on the Scope row, and which Leagues are hidden. */
    leagues: leagueSettingsSchema,
    /** Kalshi prices as cents (61¢) or as a payout multiplier (1.6×). */
    priceDisplay: z.enum(['cents', 'multiplier']),
    /** Their Timeline tabs, as `GET /api/v1/timeline/scopes` answers. */
    scopes: scopesSchema,
    /**
     * The device this token signed in, and what it may do now: `trade` and
     * `roster` come and go as the Viewer switches them on the Agents page.
     * Null for an Agent's token or the session cookie. Always sent; optional
     * here because clients built before it don't read it.
     */
    device: z
      .object({ name: z.string(), scopes: z.array(tokenScopeSchema) })
      .nullable()
      .optional(),
    /** The demo sign-in: everything here is made up (docs/adr/0027). */
    demo: z.literal(true).optional(),
  })
  .meta({ id: 'Viewer' })

/**
 * The change's catch-up cursor (docs/adr/0013, "Catch-up"): it only grows.
 * Keep the highest seen, and after a reconnect ask
 * `/api/v1/timeline/changes?since=` it.
 */
const seqSchema = int()

const upsertEvent = {
  type: z.literal('upsert'),
  item: timelineItemSchema,
}
const removeEvent = {
  type: z.literal('remove'),
  id: z.string(),
  gameId: z.string(),
}
const gameEvent = { type: z.literal('game'), game: gameSummarySchema }

/** What a Viewer's socket receives as the Timeline changes. */
export const timelineEventSchema = z
  .discriminatedUnion('type', [
    z.object({ ...upsertEvent, seq: seqSchema.optional() }),
    z.object({ ...removeEvent, seq: seqSchema.optional() }),
    z.object({ ...gameEvent, seq: seqSchema.optional() }),
  ])
  .meta({ id: 'TimelineEvent' })

/** A change as `/timeline/changes` answers it: an event with its cursor. */
export const timelineChangeSchema = z
  .discriminatedUnion('type', [
    z.object({ ...upsertEvent, seq: seqSchema }),
    z.object({ ...removeEvent, seq: seqSchema }),
    z.object({ ...gameEvent, seq: seqSchema }),
  ])
  .meta({ id: 'TimelineChange' })

/**
 * `GET /api/v1/timeline/changes?since=`: what changed after a cursor, in
 * order, each item or Game as it stands now.
 */
export const timelineChangesSchema = z
  .object({
    changes: z.array(timelineChangeSchema),
    /** Pass as `since` next time (the last change looked at, kept or not). */
    cursor: seqSchema,
    /** More changes wait past `cursor`: ask again at once. */
    more: z.boolean(),
    /**
     * The cursor is older than the changes kept (or unknown): nothing
     * here; read the Timeline again (`/timeline`, `/games`) instead.
     */
    reset: z.boolean(),
  })
  .meta({ id: 'TimelineChanges' })

/** One `/live` frame is a JSON array of these. */
export const liveFrameSchema = z
  .array(timelineEventSchema)
  .meta({ id: 'LiveFrame' })

/** `GET /api/v1/reactions`: the Viewer's own Reactions, newest first. */
export const myReactionsSchema = z
  .object({
    reactions: z.array(
      z.object({
        item: timelineItemSchema,
        emoji: reactionSchema,
        reactedAt: z.string(),
      }),
    ),
    /** Pass as `before` for the next page; null at the end. */
    nextBefore: z.string().nullable(),
  })
  .meta({ id: 'MyReactions' })

// ─── The Outlook (CONTEXT.md): what each live Game still holds ─────────────
// Computed by src/lib/outlook/outlook.ts. Every figure and word is ready to
// draw, so no client works out "6 more" for itself.

/** What an Outlook's line is about, for its mark. */
const outlookSubjectSchema = z
  .object({
    kind: z.enum(['player', 'team', 'game']),
    playerId: z.string().nullable(),
    /** The Player's Team, or the Team itself; null for a Game's total. */
    teamId: z.string().nullable(),
    /** A Player's whole name (a line's title may be only their last). */
    name: z.string().nullable(),
    headshotUrl: z.string().nullable(),
  })
  .meta({ id: 'OutlookSubject' })

/** A figure, and the smaller words that go with it. */
const outlookFigureShape = {
  /** "6 more", "181 left", "Up 3"; null when it can't be counted. */
  figure: z.string().nullable(),
  /** "19 of 25 pts", "43 so far", "41%"; null when there's no more to say. */
  detail: z.string().nullable(),
}

/** One thing the Viewer still needs from a Game. */
export const outlookLineSchema = z
  .object({
    /** The same from one read to the next while it stands. */
    id: z.string(),
    subject: outlookSubjectSchema,
    /** "Tatum", "New York win", "Under 224.5". */
    title: z.string(),
    /** Whose it is: "Combo · Your starter". */
    note: z.string(),
    ...outlookFigureShape,
    /** Its conflict's id, when it has one. */
    conflict: z.string().nullable(),
  })
  .meta({ id: 'OutlookLine' })

/** An open Prediction's Legs still open in this Game. */
export const outlookPredictionSchema = z
  .object({
    id: z.string(),
    /** "Combo · 5 legs", "Prediction". */
    label: z.string(),
    title: z.string(),
    /** "27%" */
    chance: z.string().nullable(),
    /** The most it can still pay (dollars). */
    pays: z.number(),
    /** Its price is old: when it was read. */
    staleSince: z.string().nullable(),
    legs: z.array(
      z.object({
        id: z.string(),
        subject: outlookSubjectSchema,
        /** "Brunson 30+ pts" */
        title: z.string(),
        /** "Your starter", "Opp. starter". */
        note: z.string().nullable(),
        ...outlookFigureShape,
        /** How far along a count is (0 to 1), for its meter. */
        share: z.number().nullable(),
        conflict: z.string().nullable(),
      }),
    ),
  })
  .meta({ id: 'OutlookPrediction' })

const outlookStarterSchema = z
  .object({
    playerId: z.string().nullable(),
    name: z.string(),
    /** Fantasy points ("41.0"), or in a category league their line. */
    value: z.string(),
  })
  .meta({ id: 'OutlookStarter' })

/** A Matchup's Starters in this Game. */
export const outlookMatchupSchema = z
  .object({
    leagueId: z.string(),
    name: z.string(),
    scoring: z.enum(['points', 'categories']),
    /**
     * Fantasy points from this Game alone; in a category league, the
     * categories each side leads in the whole Matchup.
     */
    mine: z.string(),
    opponent: z.string().nullable(),
    myStarters: z.array(outlookStarterSchema),
    theirStarters: z.array(outlookStarterSchema),
    /** Category leagues: the ones a Starter here could still turn. */
    categories: z.array(
      z.object({
        /** "AST" */
        label: z.string(),
        /** "88–91", the Viewer's first. */
        score: z.string(),
        figure: z.string(),
        detail: z.string(),
      }),
    ),
    /** The Matchup is old: when it was read. */
    staleSince: z.string().nullable(),
  })
  .meta({ id: 'OutlookMatchup' })

/** A Leg pulling one way on a Player and a Matchup the other. */
export const outlookConflictSchema = z
  .object({
    id: z.string(),
    playerId: z.string(),
    name: z.string(),
    need: z.object({ label: z.string(), ...outlookFigureShape }),
    starter: z.object({
      side: fantasySideSchema,
      /** "They get", "You get". */
      label: z.string(),
      value: z.string(),
      /** The Fantasy team starting them. */
      detail: z.string(),
    }),
    predictions: z.array(
      z.object({
        id: z.string(),
        title: z.string(),
        cost: z.number(),
        chance: z.string().nullable(),
        pays: z.number(),
      }),
    ),
    matchups: z.array(
      z.object({
        leagueId: z.string(),
        name: z.string(),
        mine: z.string(),
        opponent: z.string().nullable(),
        /** Starters whose Game is on now, on each side. */
        myPlaying: int(),
        theirPlaying: int(),
      }),
    ),
  })
  .meta({ id: 'OutlookConflict' })

export const outlookGameSchema = z
  .object({
    gameId: z.string(),
    /** Every line, most pressing first; show the first few. */
    lines: z.array(outlookLineSchema),
    predictions: z.array(outlookPredictionSchema),
    matchups: z.array(outlookMatchupSchema),
    conflicts: z.array(outlookConflictSchema),
    /** Nothing has come from the Game for too long: since when. */
    staleSince: z.string().nullable(),
  })
  .meta({ id: 'OutlookGame' })

/** `GET /api/v1/outlook` */
export const outlookSchema = z
  .object({
    /** When this was worked out. */
    asOf: z.string(),
    /** What the live Games below are for, each as it stands overall. */
    stakes: z.array(
      z.object({
        kind: z.enum(['prediction', 'matchup']),
        /** The Prediction's id, or the Fantasy league's. */
        id: z.string(),
        label: z.string(),
        /** "27%", "Down 13.5", "Up 5–4"; null when unpriced. */
        value: z.string().nullable(),
        staleSince: z.string().nullable(),
      }),
    ),
    /** Live Games with something in them for the Viewer. */
    games: z.array(outlookGameSchema),
    /** What's still to start today, soonest first (a few). */
    next: z.array(
      z.object({
        gameId: z.string(),
        subject: outlookSubjectSchema,
        title: z.string(),
        note: z.string(),
        startsAt: z.string(),
      }),
    ),
  })
  .meta({ id: 'Outlook' })

// ─── Predictions (read-only; docs/adr/0003) ────────────────────────────────

/** A Viewer's read-only Kalshi key, as linked in the web app. */
export const kalshiConnectionSchema = z
  .object({
    keyId: z.string(),
    status: z.enum(['ok', 'error']),
    lastError: z.string().nullable(),
    syncedAt: z.string().nullable(),
    /** How Prediction cards show profit or loss. */
    changeDisplay: z.enum(['dollars', 'percent']),
  })
  .meta({ id: 'KalshiConnection' })

/** Where a stat prop stands against its line (212 of 300 rec yds). */
export const legViewSchema = z
  .object({
    title: z.string(),
    side: z.enum(['yes', 'no']),
    /** The chance this Leg goes the Viewer's way (0–1), if priced. */
    chance: z.number().nullable(),
    status: z.enum(['pending', 'won', 'lost']),
    /**
     * Over, but neither won nor lost: its market settled in between (a
     * Player who never played), and `chance` is what it settled at. Its
     * `status` stays `pending`, for apps from before this field.
     */
    settled: z.enum(['between']).optional(),
    game: gameSummarySchema.nullable(),
    playerId: z.string().nullable(),
    playerName: z.string().nullable(),
    teamId: z.string().nullable(),
    /** A stat prop's count so far against its line (212 of 300 rec yds). */
    progress: progressSchema.nullable(),
    /** Its Kalshi event, for the event's page there (kalshi/cashOutRun.ts). */
    eventTicker: z.string().optional(),
  })
  .meta({ id: 'Leg' })

export const predictionViewSchema = z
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
    /**
     * Contracts sold before it settled, when any were. `payout` counts what
     * they brought. All of them: its `status` is `closed`, with no `result`.
     */
    sold: z.number().optional(),
    openedAt: z.string(),
    settledAt: z.string().nullable(),
    /** The chance of the Viewer's side now (0–1), if priced. */
    chance: z.number().nullable(),
    /**
     * When `chance` and `value` were last read from Kalshi (its oldest
     * undecided market); while it's open and priced. Normally within two
     * minutes, so past five say how old it is.
     */
    pricedAt: z.string().optional(),
    /** The chance they got in at: what they paid per contract. */
    entryChance: z.number().nullable(),
    /** What the position would sell for now (dollars), if priced. */
    value: z.number().nullable(),
    /** The most an open position can still pay (dollars). */
    maxPayout: z.number().optional(),
    /** The Viewer's side's chance over the last day, oldest first. */
    history: z.array(z.object({ at: z.string(), chance: z.number() })),
    legs: z.array(legViewSchema),
  })
  .meta({ id: 'Prediction' })

export const recordLegSchema = z.object({
  /** Kalshi's series: the event ticker's first part ("KXNFLTD"). */
  series: z.string(),
  playerProp: z.boolean(),
  status: z.enum(['won', 'lost', 'pending']),
})

export const recordEntrySchema = z
  .object({
    id: z.string(),
    kind: z.enum(['single', 'combo']),
    title: z.string(),
    cost: z.number(),
    status: z.enum(['open', 'settled', 'closed']),
    result: z.enum(['won', 'lost', 'void']).nullable(),
    pnl: z.number().nullable(),
    /** Contracts sold before it settled, when any were. */
    sold: z.number().optional(),
    /** When it was made (Kalshi's first fill), else first seen. */
    madeAt: z.string(),
    settledAt: z.string().nullable(),
    /**
     * The chance they bought in at: what they paid per contract (the
     * implied chance of their side). Null when it can't be known.
     */
    entryChance: z.number().nullish(),
    legs: z.array(recordLegSchema),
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

export const lineupPlayerSchema = z
  .object({
    /**
     * ESPN's player id (an ESPN athlete id; negative for D/ST). For another
     * provider, a stand-in unique within the league (see sleeper/read.ts).
     */
    espnId: int(),
    /** The provider's own player id, when that isn't ESPN. */
    sourcePlayerId: z.string().optional(),
    /** A headshot found for the Player (when ESPN's id can't give one). */
    headshot: z.string().nullish(),
    /** Our Player, once matched (for links, the feed and Alerts). */
    playerId: z.string().nullish(),
    name: z.string(),
    slot: z.string(),
    slotId: int(),
    /** ESPN's position id (football: 1 QB, 2 RB, 3 WR, 4 TE, 5 K, 16 D/ST). */
    positionId: int().nullable(),
    starter: z.boolean(),
    /** Fantasy points this scoring period so far (null before any stats). */
    points: z.number().nullable(),
    projected: z.number().nullable(),
    proTeamId: int().nullable(),
    injury: z.string().nullable(),
    /** ESPN: the share of its leagues that roster the Player (0–100). */
    owned: z.number().optional(),
    /** Where this period's points came from: each stat's value and points. */
    breakdown: z.array(
      z.object({
        statId: int(),
        /** The stat's name, when it isn't one of ESPN's stat ids. */
        label: z.string().optional(),
        value: z.number(),
        points: z.number(),
      }),
    ),
    /** Category leagues: their line today in the league's categories. */
    dayLine: z
      .array(z.object({ label: z.string(), value: z.string() }))
      .nullish(),
    /** Category leagues: their raw stats that day, by ESPN stat id. */
    dayStats: z.record(z.string(), z.number()).nullish(),
    /** Our Team, its logo and abbreviation (for D/ST, and the Game's state). */
    teamId: z.string().nullish(),
    teamLogo: z.string().nullish(),
    teamAbbrev: z.string().nullish(),
  })
  .meta({ id: 'LineupPlayer' })

export const matchupSideSchema = z
  .object({
    teamId: int(),
    name: z.string(),
    abbrev: z.string(),
    logo: z.string().nullable(),
    record: z.string().nullable(),
    /** Live Fantasy points (Starters). */
    score: z.number(),
    projected: z.number().nullable(),
    lineup: z.array(lineupPlayerSchema),
    /**
     * Category leagues: the whole matchup so far, a row per Player who's on
     * the roster or counted this matchup, `dayStats` holding their matchup
     * line. `starter` marks who counted.
     */
    summary: z.array(lineupPlayerSchema).nullish(),
  })
  .meta({ id: 'MatchupSide' })

export const categoryResultSchema = z
  .object({
    statId: int(),
    label: z.string(),
    reverse: z.boolean(),
    mine: z.string(),
    opponent: z.string(),
    /** The values behind `mine` and `opponent` (null: nothing yet, or none). */
    mineValue: z.number().nullish(),
    opponentValue: z.number().nullish(),
    leader: z.enum(['mine', 'opponent', 'tie']).nullable(),
  })
  .meta({ id: 'CategoryResult' })

/** One side of another Matchup in the league, as its scoreboard shows it. */
export const leagueMatchupSideSchema = z.object({
  teamId: int(),
  name: z.string(),
  abbrev: z.string(),
  logo: z.string().nullable(),
  record: z.string().nullable(),
  /** Fantasy points, or in a category league the categories it leads. */
  score: z.number(),
})

/** Another Matchup in the Viewer's league: two teams, or one on a bye. */
export const leagueMatchupSchema = z
  .object({
    left: leagueMatchupSideSchema,
    right: leagueMatchupSideSchema.nullable(),
    /** Category leagues: categories neither side leads. */
    ties: int().optional(),
  })
  .meta({ id: 'LeagueMatchup' })

export const matchupViewSchema = z
  .object({
    sport: fantasySportSchema,
    leagueName: z.string(),
    scoringType: z.string(),
    matchupPeriod: int(),
    scoringPeriod: int(),
    mine: matchupSideSchema,
    /** Null on a bye week. */
    opponent: matchupSideSchema.nullable(),
    /**
     * Category leagues: each category's values and leader. Each side's
     * `score` is then the categories it leads; ties are counted here.
     */
    categories: z.array(categoryResultSchema).nullish(),
    ties: int().optional(),
    /** Category leagues: each category from today's Starters alone. */
    today: z.array(categoryResultSchema).nullish(),
    /** The matchup's scoring periods (days), first to last. */
    days: z.array(int()).optional(),
    /**
     * The league's other Matchups this period, as scores: the Viewer's own
     * Matchup only (each opens in full on demand, readLeagueMatchup).
     */
    others: z.array(leagueMatchupSchema).optional(),
    /**
     * When it was read from its provider, once stored: a failed sync keeps
     * the last one, so its age is how old the scores are.
     */
    asOf: z.string().optional(),
  })
  .meta({ id: 'Matchup' })

/**
 * The Viewer's own Starters who are out with a Game still to come, and who
 * can take their place (docs/adr/0019).
 */
export const lineupGuardSchema = z
  .object({
    /** ESPN's scoring period it's about: now's. */
    period: int(),
    /** When it's too late: the first lock among those who'd move. */
    locksAt: z.string(),
    out: z.array(
      z.object({
        espnId: int(),
        name: z.string(),
        slot: z.string(),
        injury: z.string(),
        locksAt: z.string(),
        /** Who comes off the bench for them; null when no one can. */
        in: z.object({ espnId: int(), name: z.string() }).nullable(),
      }),
    ),
  })
  .meta({ id: 'LineupGuard' })

export const fantasyLeagueViewSchema = z
  .object({
    id: z.string(),
    sport: fantasySportSchema,
    provider: z.enum(['espn', 'sleeper']),
    name: z.string(),
    teamName: z.string().nullable(),
    enabled: z.boolean(),
    /** Who Has? offered from this league (opted into). */
    whoHasEnabled: z.boolean(),
    lastError: z.string().nullable(),
    updatedAt: z.string(),
    matchup: matchupViewSchema.nullable(),
    /** Left out when there's nothing wrong, or it isn't known. */
    guard: lineupGuardSchema.optional(),
  })
  .meta({ id: 'FantasyLeague' })

export const standingsRowSchema = z.object({
  teamId: int(),
  name: z.string(),
  abbrev: z.string(),
  logo: z.string().nullable(),
  /** Place in the league, 1 first. */
  rank: int(),
  wins: int(),
  losses: int(),
  ties: int(),
  /** Points leagues: Fantasy points scored and allowed this season. */
  pointsFor: z.number().nullable(),
  pointsAgainst: z.number().nullable(),
  /** "W3", "L1": the current run of results (null before any). */
  streak: z.string().nullable(),
  /** The Viewer's team. */
  mine: z.boolean(),
})

export const standingsSchema = z
  .object({
    /** First place to last. */
    rows: z.array(standingsRowSchema),
    /** How many teams make the playoffs (null when the league doesn't say). */
    playoffTeams: int().nullable(),
  })
  .meta({ id: 'Standings' })

/** A Player as the leaders show them, with the Fantasy team that has them. */
export const leaderPlayerSchema = lineupPlayerSchema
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
    starter: true,
  })
  .extend({
    /** Fantasy points, or the Category's count. */
    points: z.number(),
    fantasyTeamId: int(),
    fantasyTeam: z.string(),
    mine: z.boolean(),
  })
  .meta({ id: 'LeaderPlayer' })

/** A Player's place in a Category: `points` holds their value. */
export const categoryPlaceSchema = leaderPlayerSchema.extend({
  /** Their value, as the Category shows it. */
  value: z.string(),
  /** A rate's parts: "8-15", "5.1 IP". */
  parts: z.string().optional(),
})

/** One Category's top Players, its leader first. */
export const categoryLeadersSchema = z
  .object({
    statId: int(),
    label: z.string(),
    /**
     * Lower wins (ERA, turnovers): a rate then ranks lowest first, and a
     * count most first, as who's costing their side the Category.
     */
    reverse: z.boolean(),
    /** A rate's volume to rank: "5+ FGA". */
    minimum: z.string().optional(),
    /** At most TOP_PLAYERS. */
    players: z.array(categoryPlaceSchema),
  })
  .meta({ id: 'CategoryLeaders' })

/** A Fantasy team's place in a Category: its total, as the Category shows it. */
export const teamPlaceSchema = z.object({
  teamId: int(),
  name: z.string(),
  abbrev: z.string(),
  value: z.string(),
  mine: z.boolean(),
})

/** One Category's every team, its leader first. */
export const teamCategoryLeadersSchema = z
  .object({
    statId: int(),
    label: z.string(),
    /** Lower wins (ERA, turnovers): ranked lowest first. */
    reverse: z.boolean(),
    /** Every team with a total, best first. */
    teams: z.array(teamPlaceSchema),
  })
  .meta({ id: 'TeamCategoryLeaders' })

export const teamLeaderSchema = z.object({
  teamId: int(),
  name: z.string(),
  abbrev: z.string(),
  score: z.number(),
  mine: z.boolean(),
})

export const positionLeadersSchema = z.object({
  /** ESPN's position id (fantasy/sports.ts). */
  positionId: int(),
  /** Best first. */
  players: z.array(leaderPlayerSchema),
})

export const scoringLeadersSchema = z
  .object({
    scoringPeriod: int(),
    /** Points leagues: the top Players this scoring period, best first. */
    players: z.array(leaderPlayerSchema),
    /** Points leagues: each position's top Players this scoring period. */
    positions: z.array(positionLeadersSchema).optional(),
    /** Category leagues: each Category's top Players today. */
    categories: z.array(categoryLeadersSchema),
    /** Category leagues: each Category's top Players over the matchup. */
    matchupCategories: z.array(categoryLeadersSchema).optional(),
    /** Category leagues: each Category's teams ranked on today's Starters. */
    teamCategories: z.array(teamCategoryLeadersSchema).optional(),
    /** Category leagues: each Category's teams ranked over the matchup. */
    matchupTeamCategories: z.array(teamCategoryLeadersSchema).optional(),
    /** Points leagues: every team's score this matchup, best first. */
    teams: z.array(teamLeaderSchema),
  })
  .meta({ id: 'ScoringLeaders' })

export const espnProfileSchema = z.enum(['read', 'none', 'unread'])

export const espnConnectionSchema = z
  .object({
    status: z.enum(['ok', 'error']),
    lastError: z.string().nullable(),
    syncedAt: z.string().nullable(),
    /** Roster moves turned on (docs/adr/0010). */
    movesEnabled: z.boolean(),
    /**
     * How the last look for leagues went: `none` is no profile at ESPN for
     * that sign-in, `unread` ESPN not answering. Null before one's kept.
     */
    profile: espnProfileSchema.nullable(),
  })
  .meta({ id: 'EspnConnection' })

export const sleeperConnectionSchema = z
  .object({
    username: z.string(),
    status: z.enum(['ok', 'error']),
    lastError: z.string().nullable(),
    syncedAt: z.string().nullable(),
  })
  .meta({ id: 'SleeperConnection' })

/**
 * `GET /api/v1/fantasy/:leagueId`: one of the Viewer's leagues for its
 * page: the league, its Standings and its Scoring leaders.
 */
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

/** What cashing out would bring now: `POST …/cash-out/quote`. */
export const cashOutQuoteSchema = z
  .object({
    kind: z.enum(['single', 'combo']),
    /** The cash out's id: send it back to sell, read a Combo's by it. */
    cashOutId: z.string(),
    predictionId: z.string(),
    side: z.enum(['yes', 'no']),
    count: z.number(),
    /**
     * A single's price now. Null for a Combo until market makers answer:
     * read `GET /api/v1/cash-outs/{cashOutId}` for its best quote.
     */
    quote: z
      .object({
        quoteId: z.string(),
        /** Per contract, in dollars: the best bid for the side held. */
        price: z.number(),
        /** Per contract, in dollars: the worst the order may fill at. */
        limitPrice: z.number(),
        /** All `count` contracts at `price`, Kalshi's fee and what's left. */
        ...moneySchema,
        /** `count × limitPrice`: send it back as `minProceeds`. */
        minProceeds: z.number(),
      })
      .nullable(),
    /** Past this, selling answers 409 `quote_expired`: ask again. */
    expiresAt: z.string(),
    /** A Combo's request Kalshi refused (nothing was sent), else null. */
    error: z.string().nullable(),
  })
  .meta({ id: 'CashOutQuote' })

/** A cash out as it stands: the record a sheet shows. */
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
    /** A Combo's best quote right now, while it's quoting. */
    quote: z
      .object({ id: z.string(), price: z.number(), ...moneySchema })
      .nullable(),
    error: z.string().nullable(),
  })
  .meta({ id: 'CashOut' })

/**
 * An Agent's proposed Kalshi order (docs/adr/0008), as kept. Its row
 * (tradeProposals) is the source; the check at the bottom holds the two
 * together.
 */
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
    count: int(),
    limitCents: int(),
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
    /** Pending first, then the rest, newest first. */
    trades: z.array(tradeProposalSchema),
  })
  .meta({ id: 'Trading' })

/** `POST /api/v1/trades/{id}/approve` and `…/reject` (null: not waiting). */
export const tradeDecisionSchema = tradeProposalSchema
  .nullable()
  .meta({ id: 'TradeDecision' })

export const movePlayerSchema = z
  .object({ espnId: int(), name: z.string() })
  .meta({ id: 'MovePlayer' })

/**
 * When an add or drop lands, as ESPN has it: in basketball and baseball
 * that's the next day once the day's first Game has started.
 */
export const landsOnSchema = z
  .object({
    /** ESPN's scoring period: a day; in football, the week. */
    period: int(),
    /** Its day (YYYY-MM-DD). Null in football, or if it isn't known. */
    date: z.string().nullable(),
    /** It's the current day or week. */
    isNow: z.boolean(),
  })
  .meta({ id: 'LandsOn' })

/** A roster move as kept, with its outcome (docs/adr/0010). */
export const fantasyMoveSchema = z
  .object({
    id: z.string(),
    kind: z.enum(['add', 'claim', 'drop']),
    add: movePlayerSchema.nullable(),
    drop: movePlayerSchema.nullable(),
    /** A claim's bid, where the league bids. */
    bid: int().nullable(),
    /** When it lands. Null for a claim: when waivers run, if it wins. */
    landsOn: landsOnSchema.nullable(),
    /**
     * - sending: on its way (a move stuck here, its Worker gone, is unknown)
     * - done: ESPN made it (a claim: won)
     * - pending: a claim ESPN took, waiting for the league's waivers to run
     * - lost: a claim another team won
     * - refused: ESPN said no, so nothing changed
     * - unknown: sent, but no answer came back; it may have gone through
     */
    status: z.enum([
      'sending',
      'done',
      'pending',
      'lost',
      'refused',
      'unknown',
    ]),
    /** ESPN's reason, or why it settled as it did. */
    reason: z.string().nullable(),
    createdAt: z.string(),
    updatedAt: z.string(),
  })
  .meta({ id: 'FantasyMove' })

/** A Player in a move, enough for their name, Team and headshot. */
export const activityPlayerSchema = lineupPlayerSchema.pick({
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
})

/** One of the Viewer's Players, as the move sheet offers them to drop. */
export const rosterPlayerSchema = activityPlayerSchema
  .extend({
    slot: z.string(),
    starter: z.boolean(),
    injury: z.string().nullable(),
  })
  .meta({ id: 'RosterPlayer' })

/** A budget league's bidding, read from ESPN now. */
export const moveBudgetSchema = z.object({
  left: int(),
  total: int(),
  minimum: int(),
})

/** `GET /api/v1/fantasy/{leagueId}/moves`: what the move sheet offers. */
export const moveOptionsSchema = z
  .object({
    /** The Viewer turned roster moves on for ESPN. */
    enabled: z.boolean(),
    /** Their team as last synced, starters first. */
    roster: z.array(rosterPlayerSchema),
    /** A budget league's bidding, read from ESPN now (null: no budget). */
    budget: moveBudgetSchema.nullable(),
    /**
     * When an add or drop made now lands (not a claim). Null when moves
     * are off or ESPN couldn't be read.
     */
    landsOn: landsOnSchema.nullable(),
    /** Their latest moves here, newest first. */
    moves: z.array(fantasyMoveSchema),
  })
  .meta({ id: 'MoveOptions' })

/** A Player's figures over a span, for the table's columns. */
export const spanStatsSchema = z
  .object({
    /**
     * Their line by ESPN stat id, as the league's Categories need it: per
     * game in basketball, totals in baseball. Null in a points league.
     */
    stats: z.record(z.string(), z.number()).nullable(),
    /** Fantasy points over the span, and per game (points leagues). */
    points: z.number().nullable(),
    average: z.number().nullable(),
  })
  .meta({ id: 'SpanStats' })

/** A Team's next Game (ESPN's pro schedule). */
export const nextGameSchema = z.object({
  /** When it starts, epoch ms. */
  startsAt: int(),
  /** The other Team's abbreviation ("LAL"), when ESPN names it. */
  opponent: z.string().nullable(),
  /** At home ("vs LAL") rather than away ("@ LAL"). */
  home: z.boolean(),
  /** ESPN hasn't set the start time yet: show the day only. */
  tbd: z.boolean(),
})

/** ESPN's scoring period: a day; in football, the week (no date). */
export const lineupPeriodSchema = landsOnSchema
  .omit({ isNow: true })
  .meta({ id: 'LineupPeriod' })

/** One kind of place in a league's Lineup, and how many it has. */
export const lineupSlotSchema = z
  .object({
    slotId: int(),
    slot: z.string(),
    kind: z.enum(['starter', 'bench', 'ir']),
    count: int(),
  })
  .meta({ id: 'LineupSlot' })

/** A Player in the Lineup being set. */
export const lineupEntrySchema = lineupPlayerSchema
  .omit({ breakdown: true, dayStats: true, owned: true })
  .extend({
    /** Fantasy points a game this season (null in a category league). */
    average: z.number().nullable(),
    lock: z.object({
      /** ESPN's own lock: they can't change slot in this period. */
      locked: z.boolean(),
      /** `game_started`, `first_game` or `period_over`; may gain more. */
      reason: z.string().nullable(),
      /** When they lock by the schedule, to show only. */
      at: z.string().nullable(),
    }),
    /** Every place they can go, and when that would land. */
    moves: z.array(z.object({ slotId: int(), landsOn: landsOnSchema })),
    /** Their Games in the period. Null if the schedule couldn't be read. */
    games: z.array(nextGameSchema).nullable(),
  })
  .meta({ id: 'LineupEntry' })

/** `GET /api/v1/fantasy/{leagueId}/lineup`: read from ESPN now. */
export const fantasyLineupSchema = z
  .object({
    period: lineupPeriodSchema,
    periods: z.object({
      unit: z.enum(['day', 'week']),
      /** ESPN's own idea of now. */
      current: lineupPeriodSchema,
      last: lineupPeriodSchema,
    }),
    /** Stands for who is in which slot: sent back with a change. */
    revision: z.string(),
    editable: z.boolean(),
    readOnlyReason: z
      .enum(['moves_off', 'period_over', 'season_over', 'team_locked'])
      .nullable(),
    slots: z.array(lineupSlotSchema),
    /** The screen, top to bottom; a null Player is an empty place. */
    rows: z.array(
      lineupSlotSchema
        .omit({ count: true })
        .extend({ player: lineupEntrySchema.nullable() }),
    ),
    /**
     * Whether an add made now would count in this period, and until when:
     * by the day, its first Game; null in football, or if it isn't known.
     */
    adds: z
      .object({ open: z.boolean(), until: z.string().nullable() })
      .optional(),
  })
  .meta({ id: 'FantasyLineup' })

/** A lineup change as kept, with its outcome (docs/adr/0010). */
export const lineupChangeSchema = z
  .object({
    id: z.string(),
    leagueId: z.string(),
    period: lineupPeriodSchema,
    landsOn: landsOnSchema,
    moves: z.array(
      z.object({
        espnId: int(),
        name: z.string(),
        fromSlotId: int(),
        from: z.string(),
        toSlotId: int(),
        to: z.string(),
      }),
    ),
    /**
     * - sending: on its way
     * - done: ESPN made it
     * - refused: ESPN said no, or never got it, so nothing changed
     * - unknown: sent, but it isn't known whether it went through
     */
    status: z.enum(['sending', 'done', 'refused', 'unknown']),
    reason: z.string().nullable(),
    createdAt: z.string(),
    updatedAt: z.string(),
  })
  .meta({ id: 'LineupChange' })

/** One of a league's Available players: what a roster add picks from. */
/** The Fantasy team that has a Player, in one league. */
export const rosteredBySchema = z
  .object({
    teamId: int(),
    /** That Fantasy team's name; null when it isn't known. */
    team: z.string().nullable(),
    /** The Viewer's own team. */
    mine: z.boolean(),
  })
  .meta({ id: 'RosteredBy' })

export const availablePlayerSchema = activityPlayerSchema
  .extend({
    injury: z.string().nullable(),
    /** ESPN: the share of its leagues that roster the Player (0–100). */
    owned: z.number().nullable(),
    /** ESPN: how that share moved over the last week, in points. */
    ownedChange: z.number().nullable(),
    /** ESPN: on waivers (a claim), not a free agent (an add). */
    waivers: z.boolean(),
    /** Sleeper: Fantasy points projected this week, under the league's scoring. */
    projected: z.number().nullable(),
    /** What they've done: this season, and lately (ESPN: the last 15 days). */
    stats: z
      .object({
        season: spanStatsSchema.nullable(),
        recent: spanStatsSchema.nullable(),
      })
      .optional(),
    /** Their Team's next Game (ESPN's pro schedule), when it's known. */
    nextGame: nextGameSchema.nullish(),
    /** The Fantasy team that has them here; absent when none does. */
    rosteredBy: rosteredBySchema.optional(),
  })
  .meta({ id: 'AvailablePlayer' })

/** One number on a Big night card, over the Player's normal. */
export const bigNightFigureSchema = z.object({
  /** "Points", "3PM", "Rush yards", "Fantasy". */
  label: z.string(),
  value: z.string(),
  /** "12.4 avg", or football's "9.1 proj". */
  normal: z.string(),
})

/**
 * An Available player having a Big night (CONTEXT.md, "Big night"), in
 * the league it's for.
 */
export const bigNightSchema = z
  .object({
    id: z.string(),
    leagueId: z.string(),
    leagueName: z.string(),
    sport: fantasySportSchema,
    /** Available when ESPN was last asked: `waivers` says add or claim. */
    player: availablePlayerSchema,
    game: gameSummarySchema,
    figures: z.array(bigNightFigureSchema),
  })
  .meta({ id: 'BigNight' })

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
    /** Available players having a Big night (three at most). */
    bigNights: z.array(bigNightSchema).optional(),
  })
  .meta({ id: 'Fantasy' })

/** `GET /api/v1/fantasy/{leagueId}/players`: a page of the Players tab. */
export const fantasyPlayersSchema = z
  .object({
    provider: z.enum(['espn', 'sleeper']),
    sport: fantasySportSchema,
    /** ESPN: most rostered first; Sleeper: by this week's projection. */
    order: z.enum(['owned', 'projected']),
    recentLabel: z.string().nullable(),
    perGame: z.boolean(),
    /** `all`: rostered Players too, each with `rosteredBy`. */
    who: z.enum(['available', 'all']),
    /** Asked for `all`, but who's rostered couldn't be read: they're left out. */
    rosteredMissing: z.boolean(),
    /** The position filter's choices. */
    positions: z.array(z.object({ label: z.string(), ids: z.array(int()) })),
    /** The position applied (null: all, or one not listed). */
    position: z.string().nullable(),
    span: z.enum(['season', 'recent']),
    /** Players the search and position find, across the tables. */
    found: int(),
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
        /** The column sorted by here, or null for the list's own order. */
        sort: z.string().nullable(),
        /** Players in this table before paging. */
        total: int(),
        /** This page, each with its cells as the web shows them (for `span`). */
        players: z.array(
          availablePlayerSchema.extend({
            cells: z.record(z.string(), z.string()),
          }),
        ),
      }),
    ),
    offset: int(),
    limit: int(),
    /** Another page has more in some table: ask with `offset + limit`. */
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
  'landing_changed',
  'player_locked',
  'lineup_changed',
  'rate_limited',
  'internal',
  // The reviewer's demo (docs/adr/0027): switched off there.
  'demo',
] as const
export type ApiErrorCode = (typeof API_ERROR_CODES)[number]

/** Every non-2xx answer from `/api/v1`. */
export const apiErrorSchema = z
  .object({
    error: z.object({
      code: z.enum(API_ERROR_CODES),
      message: z.string(),
      /** With `missing_scope`: the scope the token needs. */
      scope: tokenScopeSchema.optional(),
      /** With `landing_changed`: when the move would land now. */
      landsOn: landsOnSchema.optional(),
    }),
  })
  .meta({ id: 'ApiError' })
export type ApiError = z.output<typeof apiErrorSchema>

/** Everything api/schema/ holds, by file name. */
export const API_SCHEMAS = {
  'me.response': meSchema,
  'viewer.response': viewerSchema,
  'timeline.response': timelinePageSchema,
  'timeline-scopes.response': scopesSchema,
  'timeline-stakes.response': timelineStakesSchema,
  'outlook.response': outlookSchema,
  'games.response': gamesSchema,
  'game-lines.response': gameLinesSchema,
  'game-detail.response': gameDetailSchema,
  'predictions.response': predictionsSchema,
  'prediction-record.response': predictionRecordSchema,
  'fantasy.response': fantasySchema,
  'fantasy-league.response': fantasyLeaguePageSchema,
  'follows.response': followsSchema,
  'reactions.response': myReactionsSchema,
  'reaction.response': itemReactionsSchema,
  'league-order.response': leagueSettingsSchema,
  'price-display.response': priceDisplaySchema,
  'cash-out-quote.response': cashOutQuoteSchema,
  'cash-out.response': cashOutViewSchema,
  'trades.response': tradingSchema,
  'trade-decision.response': tradeDecisionSchema,
  'roster-moves.response': moveOptionsSchema,
  'fantasy-players.response': fantasyPlayersSchema,
  'roster-move.response': fantasyMoveSchema,
  'fantasy-lineup.response': fantasyLineupSchema,
  'fantasy-lineup-change.response': lineupChangeSchema,
  'timeline-changes.response': timelineChangesSchema,
  'live.frame': liveFrameSchema,
  error: apiErrorSchema,
} as const

// The one shape with another source: a TradeProposal is its D1 row
// (Drizzle's inferred type), so the schema is checked against it, both ways.
type Same<TLeft, TRight> = [TLeft] extends [TRight]
  ? [TRight] extends [TLeft]
    ? true
    : false
  : false
function same<T extends true>(): T | undefined {
  return undefined
}
same<
  Same<z.output<typeof tradeProposalSchema>, typeof tradeProposals.$inferSelect>
>()
