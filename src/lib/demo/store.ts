/**
 * The demo's database (docs/adr/0027): the world as of now, written when
 * someone in the demo asks for something, and what each demo sign-in is
 * given to start with. Server only.
 */

import { eq, inArray, lt, notInArray, sql } from 'drizzle-orm'
import { PLAYERS, TEAMS, playersOf } from './cast'
import { GAME, MARKET, RECEIVER, STAR, demoWorld } from './world'
import type { BatchItem } from 'drizzle-orm/batch'
import type { World } from './world'
import type { Database } from '@/lib/db'
import {
  apiTokens,
  espnAccounts,
  fantasyLeagues,
  fantasyPlayers,
  follows,
  games,
  itemPlayers,
  jobRuns,
  kalshiAccounts,
  kalshiMarkets,
  kalshiPrices,
  players,
  predictionLegs,
  predictions,
  sleeperAccounts,
  teams,
  timelineChanges,
  timelineItems,
  user,
  viewerSettings,
} from '@/lib/db/schema'

const FRESH_MS = 30_000
const DAY_MS = 86_400_000
const JOB = 'demo'
/** Demo sign-ins kept at once, and for how long after their last use. */
const MOST_VIEWERS = 20
const VIEWER_MS = 30 * DAY_MS

/** Rows in parts: D1 binds at most 100 parameters a statement. */
function parts<T extends object>(rows: ReadonlyArray<T>): Array<Array<T>> {
  if (rows.length === 0) return []
  const widest = Math.max(...rows.map((r) => Object.keys(r).length))
  const each = Math.max(1, Math.floor(100 / widest))
  const out: Array<Array<T>> = []
  for (let i = 0; i < rows.length; i += each) out.push(rows.slice(i, i + each))
  return out
}

const excluded = (column: string) => sql.raw(`excluded."${column}"`)

function run(db: Database, statements: Array<BatchItem<'sqlite'>>) {
  const [first, ...rest] = statements
  return db.batch([first, ...rest])
}

/** Bring the demo up to now, at most every half minute. */
export async function refreshDemo(db: Database, now: number): Promise<void> {
  const at = new Date(now).toISOString()
  // One request does it; the others read it as it stands.
  const mine = await db
    .insert(jobRuns)
    .values({ name: JOB, everyMs: FRESH_MS, lastStartedAt: at })
    .onConflictDoUpdate({
      target: jobRuns.name,
      set: { lastStartedAt: at },
      setWhere: lt(
        jobRuns.lastStartedAt,
        new Date(now - FRESH_MS).toISOString(),
      ),
    })
    .returning({ name: jobRuns.name })
  if (mine.length > 0) await writeWorld(db, demoWorld(now))
}

async function writeWorld(db: Database, world: World): Promise<void> {
  const at = new Date(world.now).toISOString()
  const had = new Set(
    (await db.select({ id: timelineItems.id }).from(timelineItems)).map(
      (r) => r.id,
    ),
  )
  const wanted = new Set(world.items.map((i) => i.id))
  const fresh = world.items.filter((i) => !had.has(i.id))
  const over = [...had].filter((id) => !wanted.has(id))
  const changes = [
    ...fresh.map((i) => ({ kind: 'upsert' as const, target: i })),
    ...world.games.map((g) => ({ kind: 'game' as const, target: g })),
  ].map(({ kind, target }) => ({
    kind,
    targetId: target.id,
    gameId: 'gameId' in target ? target.gameId : target.id,
    sportsDay: target.sportsDay,
    changedAt: at,
  }))
  const inEighties = (ids: Array<string>) =>
    Array.from({ length: Math.ceil(ids.length / 80) }, (_, i) =>
      ids.slice(i * 80, i * 80 + 80),
    )
  await run(db, [
    ...parts(Object.values(TEAMS).map((t) => ({ ...t, logoUrl: null }))).map(
      (rows) => db.insert(teams).values(rows).onConflictDoNothing(),
    ),
    ...parts(PLAYERS.map((p) => ({ ...p, headshotUrl: null }))).map((rows) =>
      db.insert(players).values(rows).onConflictDoNothing(),
    ),
    ...parts(world.games).map((rows) =>
      db
        .insert(games)
        .values(rows)
        .onConflictDoUpdate({
          target: games.id,
          set: {
            sportsDay: excluded('sports_day'),
            startsAt: excluded('starts_at'),
            status: excluded('status'),
            awayScore: excluded('away_score'),
            homeScore: excluded('home_score'),
            situation: excluded('situation'),
            box: excluded('box'),
            updatedAt: excluded('updated_at'),
          },
        }),
    ),
    ...inEighties(over).map((ids) =>
      db.delete(timelineItems).where(inArray(timelineItems.id, ids)),
    ),
    ...parts(fresh).map((rows) => db.insert(timelineItems).values(rows)),
    ...parts(
      fresh.flatMap((i) =>
        [...new Set(i.players.map((p) => p.id))].map((playerId) => ({
          itemId: i.id,
          playerId,
        })),
      ),
    ).map((rows) => db.insert(itemPlayers).values(rows)),
    ...parts(
      over.map((id) => ({
        kind: 'remove' as const,
        targetId: id,
        gameId: `gm_${id.slice(3).replace(/(_\d+)+$/, '')}`,
        sportsDay: world.sportsDay,
        changedAt: at,
      })),
    ).map((rows) => db.insert(timelineChanges).values(rows)),
    ...parts(changes).map((rows) => db.insert(timelineChanges).values(rows)),
    db
      .delete(timelineChanges)
      .where(
        lt(
          timelineChanges.changedAt,
          new Date(world.now - DAY_MS).toISOString(),
        ),
      ),
    ...parts(world.markets).map((rows) =>
      db
        .insert(kalshiMarkets)
        .values(rows)
        .onConflictDoUpdate({
          target: kalshiMarkets.ticker,
          set: {
            yesBid: excluded('yes_bid'),
            yesAsk: excluded('yes_ask'),
            lastPrice: excluded('last_price'),
            updatedAt: excluded('updated_at'),
          },
        }),
    ),
    db.delete(kalshiPrices),
    ...parts(world.prices).map((rows) => db.insert(kalshiPrices).values(rows)),
    ...world.leagues.map((l) =>
      db
        .update(fantasyLeagues)
        .set({
          matchup: l.matchup,
          leaders: l.leaders,
          rosters: l.rosters,
          updatedAt: at,
        })
        .where(eq(fantasyLeagues.leagueId, l.leagueId)),
    ),
    db.update(kalshiAccounts).set({ syncedAt: at }),
    db.update(espnAccounts).set({ syncedAt: at }),
    db.update(sleeperAccounts).set({ syncedAt: at }),
  ])
}

/** Demo sign-ins past their time, or past how many are kept. */
async function clearOld(db: Database, now: number): Promise<void> {
  const used = await db
    .select({
      viewerId: apiTokens.viewerId,
      at: sql<string>`max(coalesce(${apiTokens.lastUsedAt}, ${apiTokens.createdAt}))`,
    })
    .from(apiTokens)
    .groupBy(apiTokens.viewerId)
  const keep = used
    .filter((u) => Date.parse(u.at) > now - VIEWER_MS)
    .sort((a, b) => (a.at < b.at ? 1 : -1))
    .slice(0, MOST_VIEWERS - 1)
    .map((u) => u.viewerId)
  await db.delete(user).where(notInArray(user.id, keep))
}

/** A new person in the demo, with everything connected. Returns their id. */
export async function newDemoViewer(
  db: Database,
  now: number,
): Promise<string> {
  await clearOld(db, now)
  await refreshDemo(db, now)
  const id = `demo_${crypto.randomUUID().replaceAll('-', '')}`
  const ago = (hours: number) => new Date(now - hours * 3_600_000).toISOString()
  const at = ago(0)
  const world = demoWorld(now)

  type Leg = Pick<
    typeof predictionLegs.$inferInsert,
    'marketTicker' | 'title' | 'gameId' | 'teamId' | 'playerId'
  >
  const legs = {
    herons: {
      marketTicker: MARKET.herons,
      title: 'Harbor City wins',
      gameId: GAME.basketball,
      teamId: TEAMS.HCH.id,
    },
    star: {
      marketTicker: MARKET.star,
      title: `${STAR.name}: 25+ points`,
      gameId: GAME.basketball,
      teamId: STAR.teamId,
      playerId: STAR.id,
    },
    lanterns: {
      marketTicker: MARKET.lanterns,
      title: 'Lakeport wins',
      gameId: GAME.football,
      teamId: TEAMS.LPL.id,
    },
    receiver: {
      marketTicker: MARKET.receiver,
      title: `${RECEIVER.name}: 70+ receiving yards`,
      gameId: GAME.football,
      teamId: RECEIVER.teamId,
      playerId: RECEIVER.id,
    },
    gulls: {
      marketTicker: MARKET.gulls,
      title: 'Cape Verity wins',
      gameId: GAME.tomorrow,
      teamId: TEAMS.CVG.id,
    },
    anchors: {
      marketTicker: MARKET.anchors,
      title: 'Iron Harbor wins',
      gameId: GAME.hockey,
      teamId: TEAMS.IHA.id,
    },
    owls: {
      marketTicker: MARKET.owls,
      title: 'Northgate wins',
      gameId: GAME.lastBasketball,
      teamId: TEAMS.NGO.id,
    },
    drovers: {
      marketTicker: MARKET.drovers,
      title: 'Silver Plains wins',
      gameId: GAME.lastFootball,
      teamId: TEAMS.SPD.id,
    },
  } satisfies Record<string, Leg>

  const made: Array<typeof predictions.$inferInsert> = []
  const theirLegs: Array<typeof predictionLegs.$inferInsert> = []
  const hold = (
    held: Array<Leg>,
    contracts: number,
    cost: number,
    openedAt: string,
    over: Partial<typeof predictions.$inferInsert> = {},
  ) => {
    const combo = held.length > 1
    const ticker = combo ? 'KXDEMOCOMBO-1' : held[0].marketTicker
    const predictionId = `${id}~${ticker}`
    made.push({
      id: predictionId,
      viewerId: id,
      marketTicker: ticker,
      kind: combo ? 'combo' : 'single',
      side: 'yes',
      title: held.map((l) => l.title).join(', '),
      contracts,
      cost,
      status: 'open',
      openedAt,
      tradedAt: openedAt,
      updatedAt: at,
      ...over,
    })
    held.forEach((leg, position) =>
      theirLegs.push({
        predictionId,
        position,
        eventTicker: leg.marketTicker.split('-').slice(0, 2).join('-'),
        side: 'yes',
        gameId: null,
        teamId: null,
        playerId: null,
        ...leg,
      }),
    )
  }
  hold([legs.herons], 40, 21.6, ago(9))
  hold([legs.star], 25, 11.25, ago(9))
  hold([legs.lanterns], 30, 15.9, ago(20))
  hold([legs.receiver], 20, 10.4, ago(20))
  hold([legs.gulls], 25, 10.75, ago(26))
  hold([legs.herons, legs.lanterns, legs.anchors], 50, 8, ago(10))
  const settle = (
    won: boolean,
    contracts: number,
    cost: number,
    when: string,
  ) =>
    ({
      status: 'settled',
      result: won ? 'won' : 'lost',
      payout: won ? contracts : 0,
      pnl: Math.round(((won ? contracts : 0) - cost) * 100) / 100,
      settledAt: when,
    }) as const
  const night = new Date(
    Date.parse(`${world.sportsDay}T00:30:00Z`) + 4.5 * 3_600_000,
  ).toISOString()
  hold([legs.owls], 20, 11.4, ago(40), settle(true, 20, 11.4, night))
  hold([legs.drovers], 15, 7.05, ago(40), settle(true, 15, 7.05, night))
  // The weeks before, for the Record: their Games are long over.
  const before: Array<[string, boolean, number, number, number]> = [
    ['Red Mesa wins', false, 20, 9.8, 3],
    ['Kettle Lake wins', true, 25, 13.25, 5],
    ['Granite Falls wins', false, 10, 6.1, 8],
    ['Copper Bay wins', true, 30, 14.7, 11],
    ['Lakeport wins', true, 20, 12.2, 15],
    ['Harbor City wins', false, 25, 12, 19],
    ['Silver Plains wins', true, 15, 6.45, 23],
    ['Northgate wins', false, 20, 8.6, 27],
  ]
  before.forEach(([title, won, contracts, cost, days], i) =>
    hold(
      [{ marketTicker: `KXNBAGAME-DEMOPAST${i}-T`, title }],
      contracts,
      cost,
      ago(days * 24 + 6),
      settle(won, contracts, cost, ago(days * 24)),
    ),
  )

  const leagues = world.leagues.map((l, position) => ({
    ...l,
    id: `${id}~${l.leagueId}`,
    viewerId: id,
    position,
    updatedAt: at,
  }))
  const rostered = leagues.flatMap((l) =>
    (['mine', 'opponent'] as const).flatMap((side) =>
      (l.matchup[side]?.lineup ?? []).map((p) => ({
        leagueRowId: l.id,
        espnId: p.espnId,
        side,
        playerId: p.playerId ?? null,
        starter: p.starter,
      })),
    ),
  )
  await run(db, [
    db.insert(user).values({
      id,
      name: 'Demo',
      email: `${id}@demo.invalid`,
      emailVerified: false,
    }),
    db.insert(viewerSettings).values({ viewerId: id, firstRunDoneAt: at }),
    db.insert(follows).values(
      [
        { kind: 'team' as const, target: TEAMS.HCH.id },
        { kind: 'team' as const, target: TEAMS.LPL.id },
        { kind: 'player' as const, target: playersOf('RMC')[0].id },
      ].map((f) => ({ ...f, viewerId: id, createdAt: at })),
    ),
    // Connected in name only: there's no key, session or account behind these.
    db.insert(kalshiAccounts).values({
      viewerId: id,
      keyId: 'demo',
      keyType: 'ed25519',
      keyCiphertext: '',
      keyIv: '',
      scopes: ['read'],
      status: 'ok',
      connectedAt: ago(700),
      syncedAt: at,
    }),
    db.insert(espnAccounts).values({
      viewerId: id,
      swidCiphertext: '',
      swidIv: '',
      s2Ciphertext: '',
      s2Iv: '',
      status: 'ok',
      connectedAt: ago(700),
      syncedAt: at,
    }),
    db.insert(sleeperAccounts).values({
      viewerId: id,
      username: 'demo',
      userId: 'demo',
      status: 'ok',
      connectedAt: ago(700),
      syncedAt: at,
    }),
    ...parts(made).map((rows) => db.insert(predictions).values(rows)),
    ...parts(theirLegs).map((rows) => db.insert(predictionLegs).values(rows)),
    ...parts(leagues).map((rows) => db.insert(fantasyLeagues).values(rows)),
    ...parts(rostered).map((rows) => db.insert(fantasyPlayers).values(rows)),
  ])
  return id
}
