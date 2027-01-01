/**
 * What's sealed in each table, and how (docs/adr/0028): the one list of it.
 * A column that isn't here is readable in the database, so a new column
 * that says what somebody has goes here too. The test "every column is
 * accounted for" (sealed/move.test.ts) fails until a new one is placed.
 */

import { getTableColumns, getTableName } from 'drizzle-orm'
import type { SQLiteColumn, SQLiteTable } from 'drizzle-orm/sqlite-core'
import * as t from '@/lib/db/schema'

/** The markets and events everyone shares: nobody's, under their own key. */
export const SHARED = '*'

/** Ids of the same kind match each other, within one person's rows. */
export type MatchKind =
  'market' | 'event' | 'target' | 'game' | 'player' | 'league' | 'encounter'

export interface SealedTable {
  /** Column holding whose row it is; null: the shared tables. */
  owner: 'viewerId' | null
  /** Columns naming the row, which its sealed values are tied to. */
  key: ReadonlyArray<string>
  /** `<viewer>~<rest>` ids: the rest is a match, and whose stays readable. */
  ids?: Readonly<Record<string, MatchKind>>
  /** Ids looked up by themselves. */
  matches?: Readonly<Record<string, MatchKind>>
  /** Each sealed by itself, so it can be written by itself. */
  seals?: ReadonlyArray<string>
  /**
   * Sealed together in one column, as a row read by the thousand: always
   * written together. `blank`: what the others then hold.
   */
  box?: { into: string; blank: Readonly<Record<string, string | null>> }
}

const own = 'viewerId' as const

export const SEALED_TABLES: ReadonlyArray<[SQLiteTable, SealedTable]> = [
  [
    t.predictions,
    {
      owner: own,
      key: ['id'],
      ids: { id: 'market' },
      matches: { marketTicker: 'market' },
      seals: [
        'kind',
        'side',
        'title',
        'contracts',
        'cost',
        'alertChance',
        'result',
        'payout',
        'pnl',
        'sold',
      ],
    },
  ],
  [
    t.predictionLegs,
    {
      owner: null,
      key: ['predictionId', 'position'],
      ids: { predictionId: 'market' },
      matches: { marketTicker: 'market', gameId: 'game' },
      box: {
        into: 'title',
        blank: {
          title: '',
          eventTicker: '',
          side: '',
          teamId: null,
          playerId: null,
        },
      },
    },
  ],
  [t.recordParts, { owner: own, key: ['viewerId', 'part'], seals: ['data'] }],
  [
    t.recordEntries,
    {
      owner: own,
      key: ['predictionId'],
      ids: { predictionId: 'market' },
    },
  ],
  [
    t.fantasyLeagues,
    {
      owner: own,
      key: ['id'],
      ids: { id: 'league' },
      seals: [
        'leagueId',
        'teamId',
        'name',
        'teamName',
        'matchup',
        'standings',
        'leaders',
        'rosters',
        'lastError',
      ],
    },
  ],
  [
    t.lineupGuards,
    {
      owner: null,
      key: ['leagueRowId'],
      ids: { leagueRowId: 'league' },
      seals: ['read', 'told'],
    },
  ],
  [
    t.fantasyPlayers,
    {
      owner: null,
      key: ['leagueRowId', 'espnId', 'side'],
      ids: { leagueRowId: 'league' },
      matches: { espnId: 'player', playerId: 'player' },
    },
  ],
  [
    t.fantasyWhatIf,
    {
      owner: null,
      key: ['leagueRowId', 'season', 'week'],
      ids: { leagueRowId: 'league' },
      seals: ['matchups'],
    },
  ],
  [
    t.fantasyHistory,
    {
      owner: null,
      key: ['leagueRowId', 'season'],
      ids: { leagueRowId: 'league' },
      seals: ['data'],
    },
  ],
  [
    t.whoHas,
    {
      owner: own,
      key: ['id'],
      ids: { id: 'encounter', leagueRowId: 'league' },
      seals: ['player', 'status', 'ownerTeamId', 'options', 'guessTeamId'],
    },
  ],
  [
    t.fantasyMoves,
    {
      owner: own,
      key: ['id'],
      ids: { leagueRowId: 'league' },
      seals: ['kind', 'add', 'drop', 'bid', 'landsOn', 'reason'],
    },
  ],
  [
    t.fantasyBigNights,
    {
      owner: own,
      key: ['id'],
      ids: { id: 'encounter', leagueRowId: 'league' },
      matches: { gameId: 'game', espnId: 'player', playerId: 'player' },
      seals: ['player', 'night', 'alert'],
    },
  ],
  [
    t.lineupChanges,
    {
      owner: own,
      key: ['id'],
      ids: { leagueRowId: 'league' },
      seals: ['period', 'landsOn', 'moves', 'request', 'reason'],
    },
  ],
  [
    t.fantasyScorePoints,
    {
      owner: null,
      key: ['leagueRowId', 'at'],
      ids: { leagueRowId: 'league' },
      seals: ['mine', 'opponent'],
    },
  ],
  [
    t.fantasyNights,
    {
      owner: null,
      key: ['leagueRowId', 'sportsDay'],
      ids: { leagueRowId: 'league' },
      seals: ['mineName', 'opponentName', 'before', 'after'],
    },
  ],
  [
    t.sleeperAccounts,
    {
      owner: own,
      key: ['viewerId'],
      seals: ['username', 'userId', 'lastError'],
    },
  ],
  [
    t.apiIdempotency,
    {
      owner: own,
      key: ['tokenId', 'key'],
      seals: ['request', 'bodyHash', 'responseBody'],
    },
  ],
  [
    t.cashOutQuotes,
    {
      owner: own,
      key: ['id'],
      ids: { predictionId: 'market' },
      seals: ['count', 'cents', 'limitCents'],
    },
  ],
  [
    t.tradeProposals,
    {
      owner: own,
      key: ['id'],
      matches: { marketTicker: 'market' },
      seals: [
        'marketTitle',
        'side',
        'action',
        'count',
        'limitCents',
        'maxCostDollars',
        'note',
        'orderId',
        'filledCount',
        'avgPriceDollars',
        'feesDollars',
        'error',
      ],
    },
  ],
  [
    t.cashOuts,
    {
      owner: own,
      key: ['id'],
      ids: { predictionId: 'market' },
      matches: { marketTicker: 'market' },
      seals: [
        'title',
        'kind',
        'side',
        'count',
        'limitCents',
        'quotePrice',
        'expectedDollars',
        'rfqId',
        'quoteId',
        'orderId',
        'filledCount',
        'avgPriceDollars',
        'feesDollars',
        'error',
      ],
    },
  ],
  [t.betRequests, { owner: own, key: ['id'], seals: ['ask', 'reason'] }],
  [
    t.trendPicks,
    {
      owner: own,
      key: ['id'],
      matches: { marketTicker: 'market', gameId: 'game' },
      seals: [
        'side',
        'marketKind',
        'title',
        'gameLabel',
        'league',
        'startsAt',
        'price',
        'fair',
        'trendChance',
        'edge',
        'placedContracts',
        'placedCost',
        'pnl',
        'result',
      ],
    },
  ],
  // A market, event or name is here only because somebody held it.
  [
    t.kalshiMarkets,
    {
      owner: null,
      key: ['ticker'],
      matches: { ticker: 'market' },
      seals: ['eventTicker', 'title', 'floorStrike'],
    },
  ],
  [
    t.kalshiPrices,
    {
      owner: null,
      key: ['ticker', 'at'],
      matches: { ticker: 'market' },
    },
  ],
  [
    t.kalshiEvents,
    {
      owner: null,
      key: ['eventTicker'],
      matches: { eventTicker: 'event' },
      seals: [
        'milestoneId',
        'league',
        'startsAt',
        'homeName',
        'awayName',
        'gameId',
        'seriesTicker',
      ],
    },
  ],
  [
    t.kalshiTargets,
    {
      owner: null,
      key: ['id'],
      matches: { id: 'target' },
      seals: ['type', 'name', 'league'],
    },
  ],
]

const BY_TABLE = new Map(
  SEALED_TABLES.map(([table, spec]) => [getTableName(table), spec]),
)

export function sealedTable(table: SQLiteTable): SealedTable {
  const spec = BY_TABLE.get(getTableName(table))
  if (!spec) throw new Error(`${getTableName(table)} isn't a sealed table`)
  return spec
}

/** Nobody's table: its rows are under the shared key. */
export const isShared = (spec: SealedTable): boolean =>
  spec.owner === null && !spec.ids

/** How a query finds a column: an id naming its person, or a match. */
export function lookedUp(column: SQLiteColumn): {
  kind: MatchKind
  id: boolean
  shared: boolean
} {
  const spec = sealedTable(column.table as SQLiteTable)
  const name = Object.entries(
    getTableColumns(column.table as SQLiteTable) as Record<
      string,
      SQLiteColumn
    >,
  ).find(([, c]) => c.name === column.name)?.[0]
  const id = name && spec.ids?.[name]
  const match = name && spec.matches?.[name]
  const kind = id || match
  if (!kind) throw new Error(`${column.name} can't be looked up once sealed`)
  return { kind, id: Boolean(id), shared: isShared(spec) }
}
