/**
 * Drizzle schema for the Cloudflare D1 database: the single source of truth
 * for the database shape, drizzle-kit migrations and the Better Auth adapter.
 *
 * Better Auth tables are owned by Better Auth (copied from dreamteam; do not
 * hand-edit their shapes). App tables use Sportsline ids (`tm_…`, `pl_…`,
 * `gm_…`) everywhere; Source ids live only in `source_ids` (docs/adr/0002).
 */

import { sql } from 'drizzle-orm'
import {
  index,
  integer,
  primaryKey,
  real,
  sqliteTable,
  text,
  unique,
  uniqueIndex,
} from 'drizzle-orm/sqlite-core'
import type { EspnFound } from '@/lib/fantasy/discovery'
import type { BigNight } from '@/lib/fantasy/bigNight'
import type { AvailablePlayer } from '@/lib/fantasy/freeAgents'
import type { FantasySport } from '@/lib/fantasy/sports'
import type { CategoryResult } from '@/lib/fantasy/categories'
import type { MatchupView } from '@/lib/fantasy/matchup'
import type { ScoringLeaders } from '@/lib/fantasy/leaders'
import type { WhatIfMatchup } from '@/lib/fantasy/whatIf'
import type { HistorySeason } from '@/lib/fantasy/history'
import type { Standings } from '@/lib/fantasy/standings'
import type { LineupChange } from '@/lib/fantasy/lineup'
import type { GuardRead, GuardTold } from '@/lib/fantasy/guard'
import type {
  LandsOn,
  MoveKind,
  MovePlayer,
  MoveStatus,
} from '@/lib/fantasy/moves'
import type {
  LeagueRosters,
  WhoHasOption,
  WhoHasPlayer,
} from '@/lib/fantasy/whoHas'
import type { Conference, RowItem } from '@/lib/model/leagues'
import type {
  GameBox,
  Json,
  League,
  MilestoneKind,
  RevisedFact,
  Side,
  Significance,
  Situation,
} from '@/lib/model/types'
import type { TimelinePlayer } from '@/lib/model/timeline'

// ─── Better Auth (generated; do not hand-edit shapes) ───────────────────────

export const user = sqliteTable('user', {
  id: text('id').primaryKey(),
  name: text('name').notNull(),
  email: text('email').notNull().unique(),
  emailVerified: integer('email_verified', { mode: 'boolean' })
    .default(false)
    .notNull(),
  image: text('image'),
  createdAt: integer('created_at', { mode: 'timestamp_ms' })
    .default(sql`(cast(unixepoch('subsecond') * 1000 as integer))`)
    .notNull(),
  updatedAt: integer('updated_at', { mode: 'timestamp_ms' })
    .default(sql`(cast(unixepoch('subsecond') * 1000 as integer))`)
    .$onUpdate(() => new Date())
    .notNull(),
})

export const session = sqliteTable(
  'session',
  {
    id: text('id').primaryKey(),
    expiresAt: integer('expires_at', { mode: 'timestamp_ms' }).notNull(),
    token: text('token').notNull().unique(),
    createdAt: integer('created_at', { mode: 'timestamp_ms' })
      .default(sql`(cast(unixepoch('subsecond') * 1000 as integer))`)
      .notNull(),
    updatedAt: integer('updated_at', { mode: 'timestamp_ms' })
      .$onUpdate(() => new Date())
      .notNull(),
    ipAddress: text('ip_address'),
    userAgent: text('user_agent'),
    userId: text('user_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
  },
  (table) => [index('session_userId_idx').on(table.userId)],
)

export const account = sqliteTable(
  'account',
  {
    id: text('id').primaryKey(),
    accountId: text('account_id').notNull(),
    providerId: text('provider_id').notNull(),
    userId: text('user_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    accessToken: text('access_token'),
    refreshToken: text('refresh_token'),
    idToken: text('id_token'),
    accessTokenExpiresAt: integer('access_token_expires_at', {
      mode: 'timestamp_ms',
    }),
    refreshTokenExpiresAt: integer('refresh_token_expires_at', {
      mode: 'timestamp_ms',
    }),
    scope: text('scope'),
    password: text('password'),
    createdAt: integer('created_at', { mode: 'timestamp_ms' })
      .default(sql`(cast(unixepoch('subsecond') * 1000 as integer))`)
      .notNull(),
    updatedAt: integer('updated_at', { mode: 'timestamp_ms' })
      .$onUpdate(() => new Date())
      .notNull(),
  },
  (table) => [index('account_userId_idx').on(table.userId)],
)

export const verification = sqliteTable(
  'verification',
  {
    id: text('id').primaryKey(),
    identifier: text('identifier').notNull(),
    value: text('value').notNull(),
    expiresAt: integer('expires_at', { mode: 'timestamp_ms' }).notNull(),
    createdAt: integer('created_at', { mode: 'timestamp_ms' })
      .default(sql`(cast(unixepoch('subsecond') * 1000 as integer))`)
      .notNull(),
    updatedAt: integer('updated_at', { mode: 'timestamp_ms' })
      .default(sql`(cast(unixepoch('subsecond') * 1000 as integer))`)
      .$onUpdate(() => new Date())
      .notNull(),
  },
  (table) => [index('verification_identifier_idx').on(table.identifier)],
)

/**
 * Who may make an account (docs/adr/0023): the owner's list, edited on the
 * admin screen. It's read only when a new account would be made.
 */
export const signUpList = sqliteTable('sign_up_list', {
  /** As `listedEmail` writes it, so case, spaces and Gmail's dots don't matter. */
  key: text('key').primaryKey(),
  /** As the owner typed it, less the spaces: what the admin screen shows. */
  email: text('email').notNull(),
  addedAt: text('added_at').notNull(),
})

// ─── Identity (docs/adr/0002) ───────────────────────────────────────────────

export const teams = sqliteTable('teams', {
  id: text('id').primaryKey(),
  league: text('league').$type<League>().notNull(),
  name: text('name').notNull(),
  abbreviation: text('abbreviation').notNull(),
  logoUrl: text('logo_url'),
})

export const players = sqliteTable(
  'players',
  {
    id: text('id').primaryKey(),
    league: text('league').$type<League>().notNull(),
    name: text('name').notNull(),
    /** Current Team, from the nightly roster sync; null until synced. */
    teamId: text('team_id'),
    position: text('position'),
    /** A headshot from the Source's CDN, from the roster sync. */
    headshotUrl: text('headshot_url'),
  },
  (table) => [index('players_league_name_idx').on(table.league, table.name)],
)

/** Maps a Source's own id for a Team, Player or Game to Sportsline's id. */
export const sourceIds = sqliteTable(
  'source_ids',
  {
    entity: text('entity').$type<'team' | 'player' | 'game'>().notNull(),
    source: text('source').notNull(),
    sourceId: text('source_id').notNull(),
    internalId: text('internal_id').notNull(),
  },
  (table) => [
    primaryKey({ columns: [table.entity, table.source, table.sourceId] }),
    index('source_ids_internal_idx').on(table.internalId),
  ],
)

// ─── Games & Timeline ───────────────────────────────────────────────────────

const GAME_IS_LIVE = `"status" in ('live', 'delayed')`

export const games = sqliteTable(
  'games',
  {
    id: text('id').primaryKey(),
    league: text('league').$type<League>().notNull(),
    sportsDay: text('sports_day').notNull(),
    startsAt: text('starts_at').notNull(),
    status: text('status').notNull(),
    awayTeamId: text('away_team_id')
      .notNull()
      .references(() => teams.id),
    homeTeamId: text('home_team_id')
      .notNull()
      .references(() => teams.id),
    awayScore: integer('away_score').notNull().default(0),
    homeScore: integer('home_score').notNull().default(0),
    /** College football: each team's AP Top 25 rank at this Game, if ranked. */
    awayRank: integer('away_rank'),
    homeRank: integer('home_rank'),
    /** College football: each team's major conference at this Game, if any. */
    awayConference: text('away_conference').$type<Conference>(),
    homeConference: text('home_conference').$type<Conference>(),
    situation: text('situation', { mode: 'json' }).$type<Situation | null>(),
    box: text('box', { mode: 'json' }).$type<GameBox | null>(),
    updatedAt: text('updated_at').notNull(),
  },
  (table) => [
    index('games_sports_day_idx').on(table.sportsDay),
    // Only the Games on now, so asking whether one is doesn't read them all.
    // A query must say it with `gameIsLive`: SQLite uses a partial index
    // only for the very condition it was made with.
    index('games_live_idx').on(table.league).where(sql.raw(GAME_IS_LIVE)),
  ],
)

/** On now, delayed included (`games_live_idx`). */
export const gameIsLive = sql.raw(`"games".${GAME_IS_LIVE}`)

export const timelineItems = sqliteTable(
  'timeline_items',
  {
    id: text('id').primaryKey(),
    gameId: text('game_id')
      .notNull()
      .references(() => games.id),
    /** The adapter's key for this item within its Game. */
    itemKey: text('item_key').notNull(),
    league: text('league').$type<League>().notNull(),
    sportsDay: text('sports_day').notNull(),
    awayTeamId: text('away_team_id').notNull(),
    homeTeamId: text('home_team_id').notNull(),
    kind: text('kind').$type<'play' | 'milestone' | 'overturn'>().notNull(),
    /** The team whose action this Play is, if any. */
    side: text('side').$type<Side>(),
    sequence: integer('sequence').notNull(),
    occurredAt: text('occurred_at').notNull(),
    segmentLabel: text('segment_label').notNull(),
    awayScore: integer('away_score').notNull(),
    homeScore: integer('home_score').notNull(),
    description: text('description').notNull(),
    playType: text('play_type'),
    significance: text('significance').$type<Significance>(),
    milestone: text('milestone').$type<MilestoneKind>(),
    status: text('status').$type<'active' | 'overturned'>().notNull(),
    revisedAt: text('revised_at'),
    /** What its Revisions changed that matters (src/lib/live/revisedFacts.ts). */
    revisedFacts: text('revised_facts', { mode: 'json' }).$type<
      Array<RevisedFact>
    >(),
    overturnOf: text('overturn_of'),
    players: text('players', { mode: 'json' })
      .$type<Array<TimelinePlayer>>()
      .notNull(),
    detail: text('detail', { mode: 'json' }).$type<Json>(),
  },
  (table) => [
    unique('timeline_items_game_key_uq').on(table.gameId, table.itemKey),
    index('timeline_items_day_time_idx').on(table.sportsDay, table.occurredAt),
  ],
)

/**
 * The Timeline's changes in the order D1 committed them: one row for each
 * event a LiveGame publishes to `/live` (an item upserted or removed, a
 * Game's update), written in the same batch as the change itself. `seq` is
 * the catch-up cursor (docs/adr/0013, "Catch-up"): AUTOINCREMENT, so it
 * only grows and is never reused, even after rows are pruned. Rows point at
 * the item or Game; what a client gets is its state when read. Kept
 * CHANGES_RETENTION_HOURS (src/lib/live/retention.ts).
 */
export const timelineChanges = sqliteTable(
  'timeline_changes',
  {
    seq: integer('seq').primaryKey({ autoIncrement: true }),
    kind: text('kind').$type<'upsert' | 'remove' | 'game'>().notNull(),
    /** The item's id (upsert, remove) or the Game's (game). */
    targetId: text('target_id').notNull(),
    gameId: text('game_id').notNull(),
    sportsDay: text('sports_day').notNull(),
    changedAt: text('changed_at').notNull(),
  },
  (table) => [index('timeline_changes_changed_at_idx').on(table.changedAt)],
)

/** Which Players each item names, for Player Follow lookups. */
export const itemPlayers = sqliteTable(
  'item_players',
  {
    itemId: text('item_id')
      .notNull()
      .references(() => timelineItems.id, { onDelete: 'cascade' }),
    playerId: text('player_id').notNull(),
  },
  (table) => [
    primaryKey({ columns: [table.itemId, table.playerId] }),
    index('item_players_player_idx').on(table.playerId),
  ],
)

/**
 * A past Sports Day's League whose schedule synced with no Games, so
 * opening that day again doesn't ask the Source every time.
 */
export const emptyDays = sqliteTable(
  'empty_days',
  {
    league: text('league').$type<League>().notNull(),
    sportsDay: text('sports_day').notNull(),
    checkedAt: text('checked_at').notNull(),
  },
  (table) => [primaryKey({ columns: [table.league, table.sportsDay] })],
)

// ─── Viewers ────────────────────────────────────────────────────────────────

/** A Viewer's Follows (CONTEXT.md). `target` is a League code, Team id or Player id. */
export const follows = sqliteTable(
  'follows',
  {
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    kind: text('kind').$type<'league' | 'team' | 'player'>().notNull(),
    target: text('target').notNull(),
    createdAt: text('created_at').notNull(),
  },
  (table) => [
    primaryKey({ columns: [table.viewerId, table.kind, table.target] }),
  ],
)

/**
 * A Viewer's Reaction to a Timeline item (CONTEXT.md): one emoji each.
 * Retention keeps a Play with a Reaction; a Removal takes its Reactions
 * with it.
 */
export const reactions = sqliteTable(
  'reactions',
  {
    itemId: text('item_id')
      .notNull()
      .references(() => timelineItems.id, { onDelete: 'cascade' }),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    emoji: text('emoji').notNull(),
    createdAt: text('created_at').notNull(),
  },
  (table) => [
    primaryKey({ columns: [table.itemId, table.viewerId] }),
    index('reactions_viewer_time_idx').on(table.viewerId, table.createdAt),
  ],
)

/** How a Viewer arranges Leagues: their order on the Scope row, and which are hidden. */
export const leagueSettings = sqliteTable('league_settings', {
  viewerId: text('viewer_id')
    .primaryKey()
    .references(() => user.id, { onDelete: 'cascade' }),
  order: text('league_order', { mode: 'json' })
    .$type<Array<RowItem>>()
    .notNull(),
  hidden: text('hidden_leagues', { mode: 'json' })
    .$type<Array<RowItem>>()
    .notNull(),
  updatedAt: text('updated_at').notNull(),
})

/** Where each Viewer stopped reading the Timeline (CONTEXT.md, "Read Marker"). */
export const readMarkers = sqliteTable('read_markers', {
  viewerId: text('viewer_id')
    .primaryKey()
    .references(() => user.id, { onDelete: 'cascade' }),
  /** occurredAt of the newest item the Viewer had seen. */
  readAt: text('read_at').notNull(),
  updatedAt: text('updated_at').notNull(),
})

/** A Viewer's device that receives Alerts (CONTEXT.md, "Alert"): one Web Push subscription. */
export const pushSubscriptions = sqliteTable(
  'push_subscriptions',
  {
    endpoint: text('endpoint').primaryKey(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    p256dh: text('p256dh').notNull(),
    auth: text('auth').notNull(),
    createdAt: text('created_at').notNull(),
    /**
     * An iPhone's: the app's API token, whose sign-out takes this with it.
     * Its endpoint is `apns:<environment>:<device token>`, and it has no
     * browser keys (''). Null for a browser. (src/lib/push/phones.ts)
     */
    tokenId: text('token_id').references(() => apiTokens.id, {
      onDelete: 'cascade',
    }),
    /** Where the device is (IANA), for a time an Alert says. */
    timeZone: text('time_zone'),
  },
  (table) => [
    index('push_subscriptions_viewer_idx').on(table.viewerId),
    uniqueIndex('push_subscriptions_token_idx').on(table.tokenId),
  ],
)

/** How much each Alert source sends a Viewer (CONTEXT.md, "Alert level"). */
export const alertSettings = sqliteTable('alert_settings', {
  viewerId: text('viewer_id')
    .primaryKey()
    .references(() => user.id, { onDelete: 'cascade' }),
  following: text('following')
    .$type<'scores' | 'finals' | 'off'>()
    .notNull()
    .default('scores'),
  predictions: text('predictions')
    .$type<'key' | 'scores' | 'off'>()
    .notNull()
    .default('key'),
  fantasy: text('fantasy')
    .$type<'key' | 'mine' | 'off'>()
    .notNull()
    .default('key'),
})

/**
 * Retired with Live Activities (docs/adr/0015): nothing reads or writes it.
 * Kept, with its rows, until a later migration drops it: D1 migrations run
 * before the Worker deploys, and the Worker before that one still read it.
 */
export const liveActivitySettings = sqliteTable('live_activity_settings', {
  viewerId: text('viewer_id')
    .primaryKey()
    .references(() => user.id, { onDelete: 'cascade' }),
  mode: text('mode')
    .$type<'auto' | 'game' | 'fantasy' | 'off'>()
    .notNull()
    .default('auto'),
  pinnedGameId: text('pinned_game_id'),
  pinnedLeagueRowId: text('pinned_league_row_id'),
  style: text('style')
    .$type<'standard' | 'ring' | 'hero' | 'terminal' | 'steps'>()
    .notNull()
    .default('hero'),
  updatedAt: text('updated_at').notNull(),
})

/**
 * The iPhones that can show a Live Activity (docs/adr/0017), one a signed-in
 * app: its ActivityKit push-to-start token, which goes with its sign-in. A
 * card's own update token is only in its LiveCard.
 */
export const liveActivityPhones = sqliteTable(
  'live_activity_phones',
  {
    tokenId: text('token_id')
      .primaryKey()
      .references(() => apiTokens.id, { onDelete: 'cascade' }),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    environment: text('environment', {
      enum: ['production', 'sandbox'],
    }).notNull(),
    startToken: text('start_token').notNull(),
    /** The person lets the app's Live Activities update often (iOS Settings). */
    frequentUpdates: integer('frequent_updates', { mode: 'boolean' }).notNull(),
    /** iOS's major version. */
    ios: integer('ios').notNull(),
    updatedAt: text('updated_at').notNull(),
  },
  (table) => [
    index('live_activity_phones_viewer_idx').on(table.viewerId),
    uniqueIndex('live_activity_phones_start_idx').on(table.startToken),
  ],
)

/**
 * Who has Live Activities switched on: a Viewer's id, or '*' for everyone.
 * No row means off, and the table is the only switch, so it needs no deploy.
 */
export const liveActivitySwitch = sqliteTable('live_activity_switch', {
  viewerId: text('viewer_id').primaryKey(),
  turnedOnAt: text('turned_on_at').notNull(),
})

/** Alerts already sent for one-time events (a Leg hitting), by key. */
export const alertMarks = sqliteTable('alert_marks', {
  key: text('key').primaryKey(),
  at: text('at').notNull(),
})

// ─── Kalshi (docs/adr/0003) ─────────────────────────────────────────────────

/** A Viewer's Kalshi connection: a read-only key, its private half sealed. */
export const kalshiAccounts = sqliteTable('kalshi_accounts', {
  viewerId: text('viewer_id')
    .primaryKey()
    .references(() => user.id, { onDelete: 'cascade' }),
  keyId: text('key_id').notNull(),
  /** `sign-in`: Kalshi's own sign-in, not a key (docs/adr/0022). */
  keyType: text('key_type').$type<'rsa' | 'ed25519' | 'sign-in'>().notNull(),
  /**
   * AES-GCM ciphertext and IV of the PEM private key, or of the sign-in's
   * tokens (base64).
   */
  keyCiphertext: text('key_ciphertext').notNull(),
  keyIv: text('key_iv').notNull(),
  scopes: text('scopes', { mode: 'json' }).$type<Array<string>>().notNull(),
  status: text('status').$type<'ok' | 'error'>().notNull(),
  lastError: text('last_error'),
  connectedAt: text('connected_at').notNull(),
  syncedAt: text('synced_at'),
  /** How Prediction cards show profit or loss: dollars or percent return. */
  changeDisplay: text('change_display')
    .$type<'dollars' | 'percent'>()
    .notNull()
    .default('dollars'),
})

/** A Viewer's Prediction (CONTEXT.md): one Kalshi market they hold. */
export const predictions = sqliteTable(
  'predictions',
  {
    id: text('id').primaryKey(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    marketTicker: text('market_ticker').notNull(),
    kind: text('kind').$type<'single' | 'combo'>().notNull(),
    side: text('side').$type<'yes' | 'no'>().notNull(),
    title: text('title').notNull(),
    contracts: real('contracts').notNull(),
    /** What the Viewer paid, in dollars. */
    cost: real('cost').notNull(),
    /** The Viewer's chance when last Alerted about it (or first seen). */
    alertChance: real('alert_chance'),
    status: text('status').$type<'open' | 'settled' | 'closed'>().notNull(),
    result: text('result').$type<'won' | 'lost' | 'void'>(),
    payout: real('payout'),
    pnl: real('pnl'),
    /** Contracts sold before it settled; null until that's known. */
    sold: real('sold'),
    /** When its fills were last checked for sales (null: not yet). */
    reconciledAt: text('reconciled_at'),
    openedAt: text('opened_at').notNull(),
    /** When the Viewer first bought in, from Kalshi's fills (null: unknown). */
    tradedAt: text('traded_at'),
    settledAt: text('settled_at'),
    updatedAt: text('updated_at').notNull(),
  },
  (table) => [
    index('predictions_viewer_idx').on(table.viewerId, table.status),
    unique('predictions_viewer_market_uq').on(
      table.viewerId,
      table.marketTicker,
    ),
  ],
)

/** One market a Prediction rests on, matched to our Game, Team or Player. */
export const predictionLegs = sqliteTable(
  'prediction_legs',
  {
    predictionId: text('prediction_id')
      .notNull()
      .references(() => predictions.id, { onDelete: 'cascade' }),
    position: integer('position').notNull(),
    marketTicker: text('market_ticker').notNull(),
    eventTicker: text('event_ticker').notNull(),
    side: text('side').$type<'yes' | 'no'>().notNull(),
    title: text('title').notNull(),
    gameId: text('game_id'),
    teamId: text('team_id'),
    playerId: text('player_id'),
  },
  (table) => [
    primaryKey({ columns: [table.predictionId, table.position] }),
    index('prediction_legs_game_idx').on(table.gameId),
    index('prediction_legs_market_idx').on(table.marketTicker),
  ],
)

/**
 * The settled part of somebody's Record, many Predictions to a row, so it's
 * opened in one go and not value by value (docs/adr/0029). Only a copy:
 * triggers on `predictions`, `prediction_legs` and `kalshi_markets`
 * (drizzle/0056) drop what has changed, and it's made again.
 */
export const recordParts = sqliteTable(
  'record_parts',
  {
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    part: integer('part').notNull(),
    /** Changes each time it's written. */
    rev: text('rev').notNull(),
    count: integer('count').notNull(),
    /** Entries, as gzipped JSON in base64. */
    data: text('data').notNull(),
  },
  (table) => [primaryKey({ columns: [table.viewerId, table.part] })],
)

/**
 * Which part has a Prediction as it is now. None, or one below zero (being
 * put in one): it's read from its own row.
 */
export const recordEntries = sqliteTable(
  'record_entries',
  {
    predictionId: text('prediction_id')
      .primaryKey()
      .references(() => predictions.id, { onDelete: 'cascade' }),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    part: integer('part').notNull(),
  },
  (table) => [
    index('record_entries_viewer_idx').on(table.viewerId, table.part),
  ],
)

/** Kalshi markets we watch, with their latest prices (dollars). */
export const kalshiMarkets = sqliteTable('kalshi_markets', {
  ticker: text('ticker').primaryKey(),
  eventTicker: text('event_ticker').notNull(),
  title: text('title').notNull(),
  yesBid: real('yes_bid'),
  yesAsk: real('yes_ask'),
  lastPrice: real('last_price'),
  /** The line a "greater than" market is over (299.5 for 300+). */
  floorStrike: real('floor_strike'),
  status: text('status'),
  /** 'yes', 'no', or 'scalar': settled in between, at settlementValue. */
  result: text('result'),
  /** What one YES contract pays (0–1), once it's determined. */
  settlementValue: real('settlement_value'),
  updatedAt: text('updated_at').notNull(),
})

/** A watched market's YES chance over time, one point a minute at most. */
export const kalshiPrices = sqliteTable(
  'kalshi_prices',
  {
    ticker: text('ticker').notNull(),
    at: text('at').notNull(),
    chance: real('chance').notNull(),
  },
  (table) => [primaryKey({ columns: [table.ticker, table.at] })],
)

/** Kalshi's real-world game behind an event, and our Game once matched. */
export const kalshiEvents = sqliteTable('kalshi_events', {
  eventTicker: text('event_ticker').primaryKey(),
  milestoneId: text('milestone_id'),
  league: text('league').$type<League>(),
  startsAt: text('starts_at'),
  homeName: text('home_name'),
  awayName: text('away_name'),
  gameId: text('game_id'),
  checkedAt: text('checked_at').notNull(),
  /**
   * The event's series (KXNFLGAME), for its page on Kalshi: read from
   * Kalshi's event, never parsed from the ticker (kalshi/links.ts).
   */
  seriesTicker: text('series_ticker'),
})

/** Kalshi's team and player records (structured targets), cached. */
export const kalshiTargets = sqliteTable('kalshi_targets', {
  id: text('id').primaryKey(),
  type: text('type').notNull(),
  name: text('name').notNull(),
  league: text('league'),
})

// ─── ESPN Fantasy (docs/adr/0004) ───────────────────────────────────────────

/** A Viewer's ESPN connection: their session cookies, sealed. */
export const espnAccounts = sqliteTable('espn_accounts', {
  viewerId: text('viewer_id')
    .primaryKey()
    .references(() => user.id, { onDelete: 'cascade' }),
  swidCiphertext: text('swid_ciphertext').notNull(),
  swidIv: text('swid_iv').notNull(),
  s2Ciphertext: text('s2_ciphertext').notNull(),
  s2Iv: text('s2_iv').notNull(),
  status: text('status').$type<'ok' | 'error'>().notNull(),
  lastError: text('last_error'),
  connectedAt: text('connected_at').notNull(),
  syncedAt: text('synced_at'),
  discoveredAt: text('discovered_at'),
  /** What that look for leagues found, in counts (fantasy/discovery.ts). */
  found: text('found', { mode: 'json' }).$type<EspnFound>(),
  /** Roster moves turned on (docs/adr/0010); off until the Viewer opts in. */
  movesEnabled: integer('moves_enabled', { mode: 'boolean' })
    .notNull()
    .default(false),
})

/** A Viewer's Sleeper connection: just who they are (Sleeper is public). */
export const sleeperAccounts = sqliteTable('sleeper_accounts', {
  viewerId: text('viewer_id')
    .primaryKey()
    .references(() => user.id, { onDelete: 'cascade' }),
  username: text('username').notNull(),
  userId: text('user_id').notNull(),
  status: text('status').$type<'ok' | 'error'>().notNull(),
  lastError: text('last_error'),
  connectedAt: text('connected_at').notNull(),
  syncedAt: text('synced_at'),
  discoveredAt: text('discovered_at'),
})

/** A Viewer's Fantasy league, with their latest Matchup (as read). */
export const fantasyLeagues = sqliteTable(
  'fantasy_leagues',
  {
    id: text('id').primaryKey(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    sport: text('sport').$type<FantasySport>().notNull(),
    /** Where the league lives: ESPN (cookies) or Sleeper (public). */
    provider: text('provider')
      .$type<'espn' | 'sleeper'>()
      .notNull()
      .default('espn'),
    leagueId: text('league_id').notNull(),
    season: integer('season').notNull(),
    teamId: integer('team_id'),
    name: text('name').notNull(),
    teamName: text('team_name'),
    enabled: integer('enabled', { mode: 'boolean' }).notNull().default(true),
    /** Who Has? offered from this league: off until the Viewer opts in. */
    whoHasEnabled: integer('who_has_enabled', { mode: 'boolean' })
      .notNull()
      .default(false),
    /** The Viewer's order for their leagues (null: after the ordered ones). */
    position: integer('position'),
    matchup: text('matchup', { mode: 'json' }).$type<MatchupView | null>(),
    /** Every team's place and record, read with the Matchup. */
    standings: text('standings', { mode: 'json' }).$type<Standings | null>(),
    /** The league's top Players and teams this scoring period. */
    leaders: text('leaders', { mode: 'json' }).$type<ScoringLeaders | null>(),
    /** Every team's Players, kept about hourly (fantasy/whoHas.ts). */
    rosters: text('rosters', { mode: 'json' }).$type<LeagueRosters | null>(),
    lastError: text('last_error'),
    updatedAt: text('updated_at').notNull(),
  },
  (table) => [index('fantasy_leagues_viewer_idx').on(table.viewerId)],
)

/**
 * A league's Starters who are out, as its last sync found them, and what
 * the Viewer has been told (docs/adr/0019). A row only once there's been one.
 */
export const lineupGuards = sqliteTable('lineup_guards', {
  leagueRowId: text('league_row_id')
    .primaryKey()
    .references(() => fantasyLeagues.id, { onDelete: 'cascade' }),
  read: text('read', { mode: 'json' }).$type<GuardRead>().notNull(),
  told: text('told', { mode: 'json' }).$type<GuardTold | null>(),
})

/** Who Lineup guard's Alerts are on for, `*` being everyone; empty is off. */
export const lineupAlertSwitch = sqliteTable('lineup_alert_switch', {
  viewerId: text('viewer_id').primaryKey(),
})

/** Each Matchup's Players, mapped to ours: for the Fantasy feed and Alerts. */
export const fantasyPlayers = sqliteTable(
  'fantasy_players',
  {
    leagueRowId: text('league_row_id')
      .notNull()
      .references(() => fantasyLeagues.id, { onDelete: 'cascade' }),
    espnId: integer('espn_id').notNull(),
    side: text('side').$type<'mine' | 'opponent'>().notNull(),
    playerId: text('player_id'),
    starter: integer('starter', { mode: 'boolean' }).notNull(),
  },
  (table) => [
    primaryKey({ columns: [table.leagueRowId, table.espnId, table.side] }),
    index('fantasy_players_player_idx').on(table.playerId),
  ],
)

/**
 * A finished week of a football points league, analyzed for its What-if
 * standings (fantasy/whatIf.ts): read once it's final, so the season's
 * weeks are each read from the provider once.
 */
export const fantasyWhatIf = sqliteTable(
  'fantasy_what_if',
  {
    leagueRowId: text('league_row_id')
      .notNull()
      .references(() => fantasyLeagues.id, { onDelete: 'cascade' }),
    season: integer('season').notNull(),
    week: integer('week').notNull(),
    matchups: text('matchups', { mode: 'json' })
      .$type<Array<WhatIfMatchup>>()
      .notNull(),
    /** Past stat corrections: read again until it is. */
    final: integer('final', { mode: 'boolean' }).notNull(),
    updatedAt: text('updated_at').notNull(),
  },
  (table) => [
    primaryKey({ columns: [table.leagueRowId, table.season, table.week] }),
  ],
)

/**
 * A season of a Viewer's league, for its History (fantasy/history.ts):
 * read once it's complete and never again; the season being played is
 * read again once it's an hour old.
 */
export const fantasyHistory = sqliteTable(
  'fantasy_history',
  {
    leagueRowId: text('league_row_id')
      .notNull()
      .references(() => fantasyLeagues.id, { onDelete: 'cascade' }),
    season: integer('season').notNull(),
    data: text('data', { mode: 'json' }).$type<HistorySeason>().notNull(),
    complete: integer('complete', { mode: 'boolean' }).notNull(),
    updatedAt: text('updated_at').notNull(),
  },
  (table) => [primaryKey({ columns: [table.leagueRowId, table.season] })],
)

/**
 * A Who Has? encounter (fantasy/whoHas.ts): an Injury Event in one of a
 * Viewer's leagues, offered once as a guess at which team has the Player.
 * One per Player and status, so an ongoing injury never comes back.
 */
export const whoHas = sqliteTable(
  'who_has',
  {
    /** League row, Player and status. */
    id: text('id').primaryKey(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    leagueRowId: text('league_row_id')
      .notNull()
      .references(() => fantasyLeagues.id, { onDelete: 'cascade' }),
    player: text('player', { mode: 'json' }).$type<WhoHasPlayer>().notNull(),
    status: text('status').notNull(),
    ownerTeamId: integer('owner_team_id').notNull(),
    options: text('options', { mode: 'json' })
      .$type<Array<WhoHasOption>>()
      .notNull(),
    createdAt: text('created_at').notNull(),
    /** Answered, or passed on (no guess). */
    answeredAt: text('answered_at'),
    guessTeamId: integer('guess_team_id'),
  },
  (table) => [index('who_has_viewer_idx').on(table.viewerId, table.createdAt)],
)

/**
 * A roster move a Viewer made in an ESPN league (docs/adr/0010), kept with
 * its outcome. Its id is the page's, so a move is only ever sent once.
 */
export const fantasyMoves = sqliteTable(
  'fantasy_moves',
  {
    id: text('id').primaryKey(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    leagueRowId: text('league_row_id')
      .notNull()
      .references(() => fantasyLeagues.id, { onDelete: 'cascade' }),
    kind: text('kind').$type<MoveKind>().notNull(),
    add: text('add', { mode: 'json' }).$type<MovePlayer | null>(),
    drop: text('drop', { mode: 'json' }).$type<MovePlayer | null>(),
    bid: integer('bid'),
    /** When ESPN lands it (null: a claim, or not kept). */
    landsOn: text('lands_on', { mode: 'json' }).$type<LandsOn | null>(),
    status: text('status').$type<MoveStatus>().notNull(),
    reason: text('reason'),
    /** The Mac app (device token) that made it; null from the web. */
    deviceTokenId: text('device_token_id'),
    deviceName: text('device_name'),
    createdAt: text('created_at').notNull(),
    updatedAt: text('updated_at').notNull(),
  },
  (table) => [
    index('fantasy_moves_viewer_idx').on(table.viewerId, table.createdAt),
    index('fantasy_moves_league_idx').on(table.leagueRowId, table.status),
  ],
)

/**
 * An Available player's Big night in one of a Viewer's leagues
 * (docs/adr/0021): the card, and a record of what an Alert would have
 * said, kept to judge the bar by.
 */
export const fantasyBigNights = sqliteTable(
  'fantasy_big_nights',
  {
    /** `<league row>:<game>:<espn id>`. */
    id: text('id').primaryKey(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    leagueRowId: text('league_row_id')
      .notNull()
      .references(() => fantasyLeagues.id, { onDelete: 'cascade' }),
    gameId: text('game_id').notNull(),
    sportsDay: text('sports_day').notNull(),
    espnId: integer('espn_id').notNull(),
    playerId: text('player_id').notNull(),
    player: text('player', { mode: 'json' }).$type<AvailablePlayer>().notNull(),
    /** Tonight against their normal, as ESPN last had it. */
    night: text('night', { mode: 'json' }).$type<BigNight>().notNull(),
    /** What an Alert would have said when it was found. None is sent. */
    alert: text('alert').notNull(),
    foundAt: text('found_at').notNull(),
    /** When ESPN last said the Player is available. */
    checkedAt: text('checked_at').notNull(),
    /** When a team in the league was found to have them. */
    goneAt: text('gone_at'),
    dismissedAt: text('dismissed_at'),
  },
  (table) => [
    index('fantasy_big_nights_viewer_idx').on(table.viewerId, table.sportsDay),
  ],
)

/**
 * A lineup change a Viewer made in an ESPN league (docs/adr/0010), kept
 * with its outcome. Its id is the app's, so it's only ever sent once, and
 * a league has one on its way at a time.
 */
export const lineupChanges = sqliteTable(
  'lineup_changes',
  {
    id: text('id').primaryKey(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    leagueRowId: text('league_row_id')
      .notNull()
      .references(() => fantasyLeagues.id, { onDelete: 'cascade' }),
    /** The Lineup it was made on, and when ESPN lands it. */
    period: text('period', { mode: 'json' })
      .$type<LineupChange['period']>()
      .notNull(),
    landsOn: text('lands_on', { mode: 'json' }).$type<LandsOn>().notNull(),
    moves: text('moves', { mode: 'json' })
      .$type<LineupChange['moves']>()
      .notNull(),
    /** What was asked, to tell a resend from the id used for another. */
    request: text('request').notNull(),
    status: text('status').$type<LineupChange['status']>().notNull(),
    reason: text('reason'),
    deviceTokenId: text('device_token_id'),
    deviceName: text('device_name'),
    createdAt: text('created_at').notNull(),
    updatedAt: text('updated_at').notNull(),
  },
  (table) => [
    index('lineup_changes_viewer_idx').on(table.viewerId, table.createdAt),
    index('lineup_changes_league_idx').on(table.leagueRowId, table.status),
    uniqueIndex('lineup_changes_sending_idx')
      .on(table.leagueRowId)
      .where(sql`${table.status} = 'sending'`),
  ],
)

/**
 * A Matchup's score over its period, a point each time it moved (or every
 * ten minutes): the race on the Matchup sheet (fantasy/race.ts).
 */
export const fantasyScorePoints = sqliteTable(
  'fantasy_score_points',
  {
    leagueRowId: text('league_row_id')
      .notNull()
      .references(() => fantasyLeagues.id, { onDelete: 'cascade' }),
    at: text('at').notNull(),
    matchupPeriod: integer('matchup_period').notNull(),
    mine: real('mine').notNull(),
    opponent: real('opponent').notNull(),
  },
  (table) => [primaryKey({ columns: [table.leagueRowId, table.at] })],
)

/** A Matchup's score at one moment, as a night keeps it. */
export interface NightScore {
  mine: number
  opponent: number
  ties?: number
  /** Category leagues: each category's two values and who led it. */
  categories?: Array<
    Pick<CategoryResult, 'label' | 'mine' | 'opponent' | 'leader'>
  >
}

/**
 * Each league's Matchup over one Sports Day, for Last night
 * (src/lib/fantasy/night.ts): the score the day began at and the last one
 * read in it. Kept a week.
 */
export const fantasyNights = sqliteTable(
  'fantasy_nights',
  {
    leagueRowId: text('league_row_id')
      .notNull()
      .references(() => fantasyLeagues.id, { onDelete: 'cascade' }),
    sportsDay: text('sports_day').notNull(),
    matchupPeriod: integer('matchup_period').notNull(),
    mineName: text('mine_name').notNull(),
    opponentName: text('opponent_name').notNull(),
    /** Null when the day's first reading came after a Game had begun. */
    before: text('before', { mode: 'json' }).$type<NightScore>(),
    after: text('after', { mode: 'json' }).$type<NightScore>().notNull(),
    /** When `after` was last known to be the score. */
    readAt: text('read_at').notNull(),
  },
  (table) => [primaryKey({ columns: [table.leagueRowId, table.sportsDay] })],
)

// ─── Sealed rows (src/lib/sealed, docs/adr/0028) ────────────────────────────

/**
 * Each person's data key, wrapped by the ROW_ENCRYPTION_KEY secret: what
 * their rows are sealed with. `*` is for the markets everyone shares. No
 * foreign key, as `*` is nobody: deleteAccount takes a person's with them.
 */
export const dataKeys = sqliteTable('data_keys', {
  owner: text('owner').primaryKey(),
  wrapped: text('wrapped').notNull(),
  /** Which secret wrapped it, for changing the secret (./sealed/keys.ts). */
  keyId: text('key_id').notNull(),
  /**
   * `moving`: written sealed, and older rows may still be plain. `sealed`:
   * every row is. `opening`: being taken back out, and written plain.
   * `plain`: all back out.
   */
  state: text('state')
    .$type<'moving' | 'sealed' | 'opening' | 'plain'>()
    .notNull(),
  createdAt: text('created_at').notNull(),
  updatedAt: text('updated_at').notNull(),
})

/**
 * Rows as they were before they were sealed, kept until the owner says to
 * clear them (./sealed/move.ts). Nothing in the app reads it.
 */
export const plainRows = sqliteTable(
  'plain_rows',
  {
    table: text('table_name').notNull(),
    rowKey: text('row_key').notNull(),
    viewerId: text('viewer_id').references(() => user.id, {
      onDelete: 'cascade',
    }),
    row: text('row', { mode: 'json' })
      .$type<Record<string, unknown>>()
      .notNull(),
    savedAt: text('saved_at').notNull(),
  },
  (table) => [
    primaryKey({ columns: [table.table, table.rowKey] }),
    index('plain_rows_viewer_idx').on(table.viewerId),
  ],
)

// ─── Operations (src/lib/ops) ───────────────────────────────────────────────

/** Errors, grouped by what went wrong, for the health page and its Alerts. */
export const errorEvents = sqliteTable('error_events', {
  /** Scope plus the message with ids and numbers taken out. */
  fingerprint: text('fingerprint').primaryKey(),
  scope: text('scope').notNull(),
  message: text('message').notNull(),
  count: integer('count').notNull(),
  firstAt: text('first_at').notNull(),
  lastAt: text('last_at').notNull(),
  /** The latest occurrence's details (ids, stack). */
  context: text('context', { mode: 'json' }).$type<Record<string, unknown>>(),
  /** When the admins were last pushed about it. */
  notifiedAt: text('notified_at'),
})

/** Each background job's heartbeat: when it ran, last worked, last failed. */
export const jobRuns = sqliteTable('job_runs', {
  name: text('name').primaryKey(),
  /** How often it should succeed (ms): older than twice this is stale. */
  everyMs: integer('every_ms').notNull(),
  lastStartedAt: text('last_started_at'),
  lastOkAt: text('last_ok_at'),
  lastErrorAt: text('last_error_at'),
  lastError: text('last_error'),
  lastDurationMs: integer('last_duration_ms'),
  runs: integer('runs').notNull().default(0),
  failures: integer('failures').notNull().default(0),
})

// ─── Sharp picks (src/lib/sharp, docs/adr/0006) ─────────────────────────────

/** A day's Sharp picks: five singles (rank 1–5) and the combo (rank 6). */
export const sharpPicks = sqliteTable(
  'sharp_picks',
  {
    /** "2026-10-05:1". */
    id: text('id').primaryKey(),
    /** The Sports Day the slate is for. */
    day: text('day').notNull(),
    rank: integer('rank').notNull(),
    kind: text('kind').$type<'single' | 'combo'>().notNull(),
    league: text('league').$type<League>(),
    gameId: text('game_id'),
    startsAt: text('starts_at').notNull(),
    /** A single's market (null for the combo). */
    marketTicker: text('market_ticker'),
    side: text('side').$type<'yes' | 'no'>(),
    marketKind: text('market_kind').$type<'moneyline' | 'spread' | 'total'>(),
    title: text('title').notNull(),
    gameLabel: text('game_label').notNull(),
    /** Kalshi's title for a single's Game ("Indiana vs Nebraska"), for its link. */
    gameTitle: text('game_title'),
    /** Fair chance of the pick (the combo's: its legs multiplied). */
    fair: real('fair').notNull(),
    /** Kalshi's price when published (the combo's: its legs multiplied). */
    price: real('price').notNull(),
    fee: real('fee').notNull(),
    edge: real('edge').notNull(),
    evPerDollar: real('ev_per_dollar').notNull(),
    grade: text('grade').$type<'strong' | 'edge' | 'thin'>().notNull(),
    sources: text('sources', { mode: 'json' })
      .$type<Array<{ source: string; prob: number }>>()
      .notNull(),
    /** The combo's legs, as singles are stored (without their own ids). */
    legs: text('legs', { mode: 'json' }).$type<Array<{
      marketTicker: string
      side: 'yes' | 'no'
      title: string
      gameLabel: string
      /** Kalshi's title for the leg's Game; absent on older legs. */
      gameTitle?: string | null
      league: League
      startsAt: string
      fair: number
      price: number
      /** Absent on legs published before form was read. */
      form?: { lean: number; note: string } | null
      currentPrice: number | null
      closingPrice: number | null
      result: 'won' | 'lost' | null
    }> | null>(),
    /** A single: what the Teams' recent form says (null: too few Games). */
    form: text('form', { mode: 'json' }).$type<{
      lean: number
      note: string
    } | null>(),
    /** The combo: the most worth paying for it on Kalshi. */
    worthItUnder: real('worth_it_under'),
    /** Re-checked through the day: Kalshi's price now and the edge left. */
    currentPrice: real('current_price'),
    currentEdge: real('current_edge'),
    checkedAt: text('checked_at'),
    /** Kalshi's price at the start (closing line value is measured on it). */
    closingPrice: real('closing_price'),
    result: text('result').$type<'won' | 'lost' | 'void'>(),
    createdAt: text('created_at').notNull(),
  },
  (table) => [index('sharp_picks_day_idx').on(table.day)],
)

// ─── Agents (docs/adr/0007) ─────────────────────────────────────────────────

/** A Viewer's API token for an Agent: only its SHA-256 hash is kept. */
export const apiTokens = sqliteTable(
  'api_tokens',
  {
    id: text('id').primaryKey(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    /** What the Viewer called it ("Grok"). */
    name: text('name').notNull(),
    tokenHash: text('token_hash').notNull().unique(),
    /** The token's first characters, to tell tokens apart on screen. */
    prefix: text('prefix').notNull(),
    /**
     * `read` always. An Agent's `trade` lets it propose Kalshi orders
     * (docs/adr/0008). A device's `account`, `trade` and `roster` let its
     * Mac app act over /api/v1 (docs/adr/0013, "Actions from native").
     */
    scopes: text('scopes', { mode: 'json' })
      .$type<Array<'read' | 'account' | 'trade' | 'roster'>>()
      .notNull(),
    /**
     * `agent`: made on the Agents page for an Agent (/mcp, and /api/v1).
     * `device`: made by a native app's sign-in (/native/connect) for
     * /api/v1 and /live only (docs/adr/0013).
     */
    kind: text('kind', { enum: ['agent', 'device'] })
      .notNull()
      .default('agent'),
    createdAt: text('created_at').notNull(),
    lastUsedAt: text('last_used_at'),
    revokedAt: text('revoked_at'),
  },
  (table) => [index('api_tokens_viewer_idx').on(table.viewerId)],
)

/**
 * `/api/v1` POSTs by `Idempotency-Key` (docs/api-v1.md): the first answer
 * is kept for 24 hours and replayed to a retry instead of acting again.
 * `pending` while the first request runs; a second one meanwhile is a 409.
 */
export const apiIdempotency = sqliteTable(
  'api_idempotency',
  {
    /** The token that sent it: keys are the client's, per token. */
    tokenId: text('token_id').notNull(),
    key: text('key').notNull(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    /** `POST /api/v1/…` and a SHA-256 of the body: a reused key must match. */
    request: text('request').notNull(),
    bodyHash: text('body_hash').notNull(),
    status: text('status', { enum: ['pending', 'done'] }).notNull(),
    responseStatus: integer('response_status'),
    responseBody: text('response_body'),
    createdAt: text('created_at').notNull(),
  },
  (table) => [
    primaryKey({ columns: [table.tokenId, table.key] }),
    index('api_idempotency_created_idx').on(table.createdAt),
  ],
)

/**
 * A single's cash-out price as `/api/v1` quoted it to a Mac app
 * (docs/adr/0012, 0013): what selling would bring, good until `expiresAt`.
 * The web shows the same price from previewCashOut and keeps it on the page.
 */
export const cashOutQuotes = sqliteTable('cash_out_quotes', {
  id: text('id').primaryKey(),
  viewerId: text('viewer_id')
    .notNull()
    .references(() => user.id, { onDelete: 'cascade' }),
  predictionId: text('prediction_id').notNull(),
  /** The cash out's id (and client order id) once it's sold. */
  cashOutId: text('cash_out_id').notNull(),
  count: real('count').notNull(),
  /** What a contract sold for when quoted, in cents. */
  cents: integer('cents').notNull(),
  /** The order's worst price: `cents` less the allowance. */
  limitCents: integer('limit_cents').notNull(),
  createdAt: text('created_at').notNull(),
  expiresAt: text('expires_at').notNull(),
})

/**
 * A Viewer's Kalshi key for trading (docs/adr/0008), apart from the
 * read-only connection: it may trade (`write::trade`) but never move money.
 */
export const kalshiTradeKeys = sqliteTable('kalshi_trade_keys', {
  viewerId: text('viewer_id')
    .primaryKey()
    .references(() => user.id, { onDelete: 'cascade' }),
  keyId: text('key_id').notNull(),
  keyType: text('key_type').$type<'rsa' | 'ed25519'>().notNull(),
  /** AES-GCM ciphertext and IV of the PEM private key (base64). */
  keyCiphertext: text('key_ciphertext').notNull(),
  keyIv: text('key_iv').notNull(),
  scopes: text('scopes', { mode: 'json' }).$type<Array<string>>().notNull(),
  /** The most one approved order may cost, fees included (dollars). */
  maxOrderDollars: real('max_order_dollars').notNull(),
  /** The most approved orders may cost in a Sports Day (dollars). */
  maxDailyDollars: real('max_daily_dollars').notNull(),
  connectedAt: text('connected_at').notNull(),
})

/** An Agent's proposed Kalshi order: nothing is sent until the Viewer approves. */
export const tradeProposals = sqliteTable(
  'trade_proposals',
  {
    id: text('id').primaryKey(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    /** The API token whose Agent proposed it (kept if the token is revoked). */
    tokenId: text('token_id').notNull(),
    agentName: text('agent_name').notNull(),
    marketTicker: text('market_ticker').notNull(),
    marketTitle: text('market_title').notNull(),
    side: text('side').$type<'yes' | 'no'>().notNull(),
    action: text('action').$type<'buy' | 'sell'>().notNull(),
    count: integer('count').notNull(),
    /** Worst price per contract the order may fill at, in cents. */
    limitCents: integer('limit_cents').notNull(),
    /** The most it can cost, fees included (dollars): what the caps count. */
    maxCostDollars: real('max_cost_dollars').notNull(),
    /** The Agent's reason, shown to the Viewer. */
    note: text('note'),
    status: text('status')
      .$type<
        | 'pending'
        | 'rejected'
        | 'cancelled'
        | 'expired'
        | 'placing'
        | 'filled'
        | 'partial'
        | 'unfilled'
        | 'failed'
        // Sent, but Kalshi's reply was lost: looked up later (reconcile.ts).
        | 'unknown'
      >()
      .notNull(),
    createdAt: text('created_at').notNull(),
    expiresAt: text('expires_at').notNull(),
    decidedAt: text('decided_at'),
    /** The Sports Day it was approved on, for the daily cap. */
    approvedDay: text('approved_day'),
    orderId: text('order_id'),
    filledCount: real('filled_count'),
    avgPriceDollars: real('avg_price_dollars'),
    feesDollars: real('fees_dollars'),
    error: text('error'),
    /** The Mac app (device token) that approved or rejected it; null from the web. */
    deviceTokenId: text('device_token_id'),
    deviceName: text('device_name'),
  },
  (table) => [
    index('trade_proposals_viewer_idx').on(table.viewerId, table.createdAt),
  ],
)

/**
 * A Viewer selling a Prediction back on Kalshi (CONTEXT.md, "Cash out";
 * docs/adr/0012). A single sells into its market's book with an order; a
 * Combo through a quote (RFQ). Its id is the order's client order id, so
 * the same cash out can never be sent twice.
 */
export const cashOuts = sqliteTable(
  'cash_outs',
  {
    id: text('id').primaryKey(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    /** The Prediction sold (kept if the Prediction is gone). */
    predictionId: text('prediction_id').notNull(),
    marketTicker: text('market_ticker').notNull(),
    title: text('title').notNull(),
    kind: text('kind').$type<'single' | 'combo'>().notNull(),
    /** The side held, and sold. */
    side: text('side').$type<'yes' | 'no'>().notNull(),
    count: real('count').notNull(),
    method: text('method').$type<'order' | 'quote'>().notNull(),
    /** An order's worst price per contract for the side sold, in cents. */
    limitCents: integer('limit_cents'),
    /** A quote's price per contract for the side sold, in dollars. */
    quotePrice: real('quote_price'),
    /** What it was expected to bring, before fees (dollars). */
    expectedDollars: real('expected_dollars'),
    status: text('status')
      .$type<
        // A Combo waiting on market makers' quotes.
        | 'quoting'
        // A Combo's quote accepted: the maker confirms, then it executes.
        | 'accepted'
        // An order sent, its answer not yet back.
        | 'placing'
        | 'filled'
        | 'partial'
        | 'unfilled'
        | 'failed'
        // A quote request dropped: no price came, or the Viewer left.
        | 'expired'
        // Sent, but Kalshi's reply was lost: looked up later.
        | 'unknown'
      >()
      .notNull(),
    rfqId: text('rfq_id'),
    quoteId: text('quote_id'),
    orderId: text('order_id'),
    filledCount: real('filled_count'),
    /** For the side sold, in dollars per contract. */
    avgPriceDollars: real('avg_price_dollars'),
    feesDollars: real('fees_dollars'),
    error: text('error'),
    createdAt: text('created_at').notNull(),
    /** When it was sent to Kalshi (an order placed, a quote accepted). */
    sentAt: text('sent_at'),
    updatedAt: text('updated_at').notNull(),
    /** The Mac app (device token) that made it; null from the web. */
    deviceTokenId: text('device_token_id'),
    deviceName: text('device_name'),
  },
  (table) => [
    index('cash_outs_viewer_idx').on(table.viewerId, table.createdAt),
  ],
)

/** Each time an Agent asks find_bet (docs/adr/0009), answered or not. */
export const betRequests = sqliteTable(
  'bet_requests',
  {
    id: text('id').primaryKey(),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    tokenId: text('token_id').notNull(),
    agentName: text('agent_name').notNull(),
    /** What was asked: Team, League, day, Slate, how many, combo legs, surprise. */
    ask: text('ask', { mode: 'json' })
      .$type<{
        team?: string
        league?: string | null
        day?: string
        slate?: string
        count: number
        legs?: number
        surprise?: boolean
      }>()
      .notNull(),
    games: integer('games').notNull(),
    picks: integer('picks').notNull(),
    /** Why nothing came back, when nothing did. */
    reason: text('reason'),
    createdAt: text('created_at').notNull(),
  },
  (table) => [
    index('bet_requests_viewer_idx').on(table.viewerId, table.createdAt),
  ],
)

/**
 * A Trend pick find_bet answered with, followed until it settles: whether
 * the Viewer placed it (on Kalshi after it was suggested) and its result.
 */
export const trendPicks = sqliteTable(
  'trend_picks',
  {
    /** "<request id>:<rank>". */
    id: text('id').primaryKey(),
    requestId: text('request_id')
      .notNull()
      .references(() => betRequests.id, { onDelete: 'cascade' }),
    viewerId: text('viewer_id')
      .notNull()
      .references(() => user.id, { onDelete: 'cascade' }),
    rank: integer('rank').notNull(),
    marketTicker: text('market_ticker').notNull(),
    side: text('side').$type<'yes' | 'no'>().notNull(),
    marketKind: text('market_kind')
      .$type<'moneyline' | 'spread' | 'total'>()
      .notNull(),
    title: text('title').notNull(),
    gameLabel: text('game_label').notNull(),
    league: text('league').$type<League>().notNull(),
    gameId: text('game_id').notNull(),
    startsAt: text('starts_at').notNull(),
    /** Kalshi's price when suggested, the blended fair, our trend's own. */
    price: real('price').notNull(),
    fair: real('fair').notNull(),
    trendChance: real('trend_chance').notNull(),
    edge: real('edge').notNull(),
    /** When the Viewer bought it, and how: an Agent's approved proposal or on Kalshi. */
    placedAt: text('placed_at'),
    placedVia: text('placed_via').$type<'agent' | 'kalshi'>(),
    placedContracts: real('placed_contracts'),
    placedCost: real('placed_cost'),
    /** Profit or loss on what was placed, once settled (dollars). */
    pnl: real('pnl'),
    result: text('result').$type<'won' | 'lost' | 'void'>(),
    settledAt: text('settled_at'),
    createdAt: text('created_at').notNull(),
  },
  (table) => [
    index('trend_picks_viewer_idx').on(table.viewerId, table.createdAt),
    index('trend_picks_market_idx').on(table.marketTicker, table.side),
  ],
)

/** A Viewer's display settings. */
export const viewerSettings = sqliteTable('viewer_settings', {
  viewerId: text('viewer_id')
    .primaryKey()
    .references(() => user.id, { onDelete: 'cascade' }),
  /** Kalshi prices as cents (54¢) or what they pay per $1, after the fee (1.79x). */
  priceDisplay: text('price_display')
    .$type<'cents' | 'multiplier'>()
    .notNull()
    .default('cents'),
  /**
   * When the Viewer finished or skipped the first-run Follow picker, or
   * first followed anything; null while it's still to offer.
   */
  firstRunDoneAt: text('first_run_done_at'),
  /** The latest Sports Day whose Last night card the Viewer dismissed. */
  lastNightDismissed: text('last_night_dismissed'),
})
