/**
 * ESPN Fantasy over HTTP for the signed-in Viewer (docs/adr/0004):
 * connect with session cookies, manage leagues, read Matchups.
 */

import { createServerFn } from '@tanstack/react-start'
import { and, eq } from 'drizzle-orm'
import { z } from 'zod'
import { EspnError } from './client'
import {
  connectEspnAs,
  connectSleeperAs,
  espnConnectInput,
  forgetEspn,
  forgetSleeper,
  sleeperConnectInput,
} from './connect'
import { leagueFromUrl } from './discovery'
import { seasonOf } from './sports'
import { leagueRowId, loadSession, syncLeague } from './sync'
import { sleeperLeagueRowId, syncAccount as syncSleeper } from './sleeper/sync'
import {
  readEspnConnection,
  readFantasyLeague,
  readFantasyLeagues,
  readSleeperConnection,
} from './read'
import {
  answerWhoHas as answerWhoHasAs,
  leagueIdInput,
  leagueMatchupInput,
  matchupDayInput,
  readLeagueActivity,
  readLeagueHistory,
  readLeagueWhatIf,
  readMatchupDay,
  readMatchupRace,
  readOtherMatchup,
  readWhoHas,
  whoHasAnswerInput,
  whoHasIdInput,
} from './extrasRead'
import { moveInput, moveOptions, sendMove } from './rosterMoves'
import {
  changeLineup,
  lineupChangeIdInput,
  lineupChangeInput,
  readLineup,
  readLineupChange,
} from './lineupChanges'
import {
  bigNightIdInput,
  dismissBigNight as dismissBigNightAs,
  readBigNights,
} from './bigNightRead'
import { readAvailablePlayers } from './availableRead'
import { readPlayerRosters } from './playerRosters'
import { saveFantasyLeagueSettings } from './leagueSettings'
import type { PlayerRosters } from './playerRosters'
import type { BigNightView } from './bigNightRead'
import type {
  EspnConnection,
  FantasyLeaguePage,
  FantasyLeagueView,
  SleeperConnection,
} from './read'
import type { MatchupDay, MatchupView } from './matchup'
import type { RacePoint } from './race'
import type { LeagueActivity } from './activity'
import type { AvailablePlayers } from './freeAgents'
import type { FantasyMove } from './moves'
import type { FantasyLineup, LineupChange } from './lineup'
import type { MoveOptions } from './rosterMoves'
import type { LeagueWhatIf } from './whatIfRead'
import type { LeagueHistory } from './history'
import type { WhoHasRecord, WhoHasView } from './extrasRead'
import type { Database } from '@/lib/db'
import { playerIdInput } from '@/lib/players/read'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv } from '@/lib/db'
import { espnAccounts, fantasyLeagues, sleeperAccounts } from '@/lib/db/schema'
import { refreshFantasy } from '@/lib/live/refreshNow'
import { sealer } from '@/lib/sealed/keys'
import { UserError } from '@/lib/userError'

export type { WhoHasRecord, WhoHasView } from './extrasRead'
export type {
  EspnConnection,
  FantasyLeaguePage,
  FantasyLeagueView,
  SleeperConnection,
} from './read'

// The reads the native app shares live in ./read (docs/adr/0013).
export const getEspnConnection = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<EspnConnection | null> =>
    readEspnConnection({ db, viewer }),
  )

/** Connect ESPN with the Viewer's session cookies (./connect). */
export const connectEspn = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { swid: string; espnS2: string }) =>
    espnConnectInput.parse(data),
  )
  .handler(({ data, context: { db, viewer } }): Promise<EspnConnection> =>
    connectEspnAs({ db, env: getCloudflareEnv(), viewer }, data),
  )

/** Forget the cookies and every Fantasy league read with them. */
export const disconnectEspn = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }) => forgetEspn({ db, viewer }))

/**
 * Turn roster moves on or off for the Viewer's ESPN connection: off until
 * they opt in (docs/adr/0010).
 */
export const setEspnMoves = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { enabled: boolean }) =>
    z.object({ enabled: z.boolean() }).parse(data),
  )
  .handler(async ({ data, context: { db, viewerId } }) => {
    await db
      .update(espnAccounts)
      .set({ movesEnabled: data.enabled })
      .where(eq(espnAccounts.viewerId, viewerId))
  })

export const syncFantasyNow = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .handler(async ({ context: { db, viewerId } }) => {
    let synced = 0
    for (const { result } of await refreshFantasy(
      getCloudflareEnv(),
      db,
      viewerId,
    )) {
      if (result.status === 'rejected') throw result.reason
      synced += result.value
    }
    return synced
  })

export const getSleeperConnection = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<SleeperConnection | null> =>
    readSleeperConnection({ db, viewer }),
  )

/** Connect Sleeper by username: public, so nothing secret is kept. */
export const connectSleeper = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { username: string }) => sleeperConnectInput.parse(data))
  .handler(({ data, context: { db, viewer } }): Promise<SleeperConnection> =>
    connectSleeperAs({ db, env: getCloudflareEnv(), viewer }, data),
  )

/** Forget the Sleeper account and its leagues. */
export const disconnectSleeper = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }) => forgetSleeper({ db, viewer }))

/** Add a league from its ESPN URL (for one discovery missed). */
export const addFantasyLeague = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { url: string }) =>
    z.object({ url: z.string().trim().max(500) }).parse(data),
  )
  .handler(async ({ data, context: { db, viewerId } }) => {
    const s = await sealer(db, viewerId)
    const sleeperId = /sleeper\.(?:com|app)\/leagues\/(\d+)/.exec(data.url)?.[1]
    if (sleeperId) {
      const account = await db
        .select({ viewerId: sleeperAccounts.viewerId })
        .from(sleeperAccounts)
        .where(eq(sleeperAccounts.viewerId, viewerId))
        .get()
      if (!account) throw new UserError('Connect Sleeper first.')
      await db
        .insert(fantasyLeagues)
        .values(
          s.row(fantasyLeagues, {
            id: sleeperLeagueRowId(viewerId, sleeperId),
            viewerId,
            sport: 'football',
            provider: 'sleeper',
            leagueId: sleeperId,
            season: new Date().getUTCFullYear(),
            name: `League ${sleeperId}`,
            updatedAt: new Date().toISOString(),
          }),
        )
        .onConflictDoUpdate({
          target: fantasyLeagues.id,
          set: { enabled: true },
        })
      await syncSleeper(getCloudflareEnv(), viewerId)
      return
    }
    const parsed = leagueFromUrl(data.url)
    if (!parsed) {
      throw new UserError(
        'Paste the league’s URL from fantasy.espn.com (with leagueId= in it) or sleeper.com/leagues/….',
      )
    }
    const env = getCloudflareEnv()
    const session = await loadSession(env, viewerId)
    if (!session) throw new UserError('Connect ESPN first.')
    const id = leagueRowId(viewerId, parsed.sport, parsed.leagueId)
    await db
      .insert(fantasyLeagues)
      .values(
        s.row(fantasyLeagues, {
          id,
          viewerId,
          sport: parsed.sport,
          leagueId: parsed.leagueId,
          season: seasonOf(parsed.sport, new Date()),
          teamId: parsed.teamId,
          name: `League ${parsed.leagueId}`,
          enabled: true,
          updatedAt: new Date().toISOString(),
        }),
      )
      .onConflictDoUpdate({
        target: fantasyLeagues.id,
        set: { enabled: true },
      })
    const row = s.open(
      fantasyLeagues,
      (await db
        .select()
        .from(fantasyLeagues)
        .where(s.is(fantasyLeagues.id, id))
        .get())!,
    )
    try {
      await syncLeague(db, session, row)
    } catch (error) {
      throw new UserError(
        error instanceof EspnError && error.status === 404
          ? 'ESPN has no such league this season.'
          : 'Couldn’t read that league from ESPN.',
      )
    }
  })

export const setFantasyLeagueEnabled = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { id: string; enabled: boolean }) =>
    z.object({ id: z.string().max(300), enabled: z.boolean() }).parse(data),
  )
  .handler(async ({ data, context: { db, viewer } }) => {
    await saveFantasyLeagueSettings(
      { db, viewer },
      { leagues: [{ id: data.id, enabled: data.enabled }] },
    )
  })

/** Opt a league into Who Has? (or out): off until the Viewer turns it on. */
export const setFantasyLeagueWhoHas = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { id: string; enabled: boolean }) =>
    z.object({ id: z.string().max(300), enabled: z.boolean() }).parse(data),
  )
  .handler(async ({ data, context: { db, viewer } }) => {
    await saveFantasyLeagueSettings(
      { db, viewer },
      { leagues: [{ id: data.id, whoHasEnabled: data.enabled }] },
    )
  })

/** Save the Viewer's order for their leagues (ids, first to last). */
export const reorderFantasyLeagues = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { ids: Array<string> }) =>
    z.object({ ids: z.array(z.string().max(300)).max(60) }).parse(data),
  )
  .handler(async ({ data, context: { db, viewer } }) => {
    await saveFantasyLeagueSettings({ db, viewer }, { order: data.ids })
  })

/** The race on a Matchup sheet: this period's score points, oldest first. */
export const getMatchupRace = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { leagueId: string }) =>
    z.object({ leagueId: leagueIdInput }).parse(data),
  )
  .handler(
    async ({ data, context: { db, viewer } }): Promise<Array<RacePoint>> =>
      (await readMatchupRace({ db, viewer }, data.leagueId)) ?? [],
  )

/** Another day of a category Matchup, for stepping through its days. */
export const getMatchupDay = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator(
    (data: { leagueId: string; scoringPeriod: number; teamId?: number }) =>
      matchupDayInput.extend({ leagueId: leagueIdInput }).parse(data),
  )
  .handler(
    async ({
      data: { leagueId, ...input },
      context: { db, viewer },
    }): Promise<MatchupDay | null> =>
      (await readMatchupDay(
        { db, env: getCloudflareEnv(), viewer },
        leagueId,
        input,
      )) ?? null,
  )

/**
 * Another Matchup in one of the Viewer's leagues, in full: read from its
 * provider now, as the Viewer's own is on each sync, and never stored.
 * Null when it isn't one of that league's Matchups any more.
 */
export const getLeagueMatchup = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { leagueId: string; teamId: number }) =>
    leagueMatchupInput.extend({ leagueId: leagueIdInput }).parse(data),
  )
  .handler(
    async ({
      data: { leagueId, ...input },
      context: { db, viewer },
    }): Promise<MatchupView | null> =>
      (await readOtherMatchup(
        { db, env: getCloudflareEnv(), viewer },
        leagueId,
        input,
      )) ?? null,
  )

/**
 * One of the Viewer's leagues for its page: the league, its Standings and
 * its Scoring leaders.
 */
export const getFantasyLeague = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { leagueId: string }) =>
    z.object({ leagueId: z.string().max(300) }).parse(data),
  )
  .handler(
    ({ data, context: { db, viewer } }): Promise<FantasyLeaguePage | null> =>
      readFantasyLeague({ db, viewer }, data.leagueId),
  )

/**
 * A Who Has? encounter to offer now, if any: one of the Viewer's open
 * ones (fresh, unanswered, in a league they show and opted into Who
 * Has?), picked at random.
 */
export const getWhoHas = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(
    ({
      context: { db, viewer },
    }): Promise<{ encounter: WhoHasView | null; record: WhoHasRecord }> =>
      readWhoHas({ db, viewer }),
  )

/**
 * Answer a Who Has? encounter (or pass on it, with no team): it's never
 * offered again. Says who has the Player, and the Viewer's record.
 */
export const answerWhoHas = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { id: string; teamId: number | null }) =>
    whoHasAnswerInput.extend({ id: whoHasIdInput }).parse(data),
  )
  .handler(
    ({
      data: { id, ...input },
      context: { db, viewer },
    }): Promise<{ ownerTeamId: number; record: WhoHasRecord } | null> =>
      answerWhoHasAs({ db, viewer }, id, input),
  )

/**
 * A Viewer's league's Activity, read from its provider while they look
 * (never stored).
 */
export const getLeagueActivity = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { leagueId: string }) =>
    z.object({ leagueId: leagueIdInput }).parse(data),
  )
  .handler(
    async ({ data, context: { db, viewer } }): Promise<LeagueActivity | null> =>
      (await readLeagueActivity(
        { db, env: getCloudflareEnv(), viewer },
        data.leagueId,
      )) ?? null,
  )

/**
 * A Viewer's league's Available players, read from its provider while
 * they look (never stored).
 */
export const getAvailablePlayers = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { leagueId: string }) =>
    z.object({ leagueId: z.string().max(300) }).parse(data),
  )
  .handler(
    async ({
      data,
      context: { db, viewer },
    }): Promise<AvailablePlayers | null> => {
      const row = await viewerLeague(db, viewer.id, data.leagueId)
      return row
        ? readAvailablePlayers(
            { db, env: getCloudflareEnv(), viewer },
            row,
            'all',
          )
        : null
    },
  )

/** Who has a Player in each of the Viewer's own leagues. */
export const getPlayerRosters = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { playerId: string }) => playerIdInput.parse(data))
  .handler(({ data, context: { db, viewer } }): Promise<PlayerRosters> =>
    readPlayerRosters({ db, viewer }, data),
  )

/** One of the Viewer's leagues, by its row id. */
async function viewerLeague(db: Database, viewerId: string, leagueId: string) {
  const s = await sealer(db, viewerId)
  return s.maybe(
    fantasyLeagues,
    await db
      .select()
      .from(fantasyLeagues)
      .where(
        and(
          s.is(fantasyLeagues.id, leagueId),
          eq(fantasyLeagues.viewerId, viewerId),
        ),
      )
      .get(),
  )
}

/**
 * What a league's move sheet offers: whether moves are on, the Viewer's
 * roster, a budget league's bidding, and their latest moves there. Null
 * outside ESPN.
 */
export const getMoveOptions = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { leagueId: string }) =>
    z.object({ leagueId: z.string().max(300) }).parse(data),
  )
  .handler(
    async ({
      data,
      context: { db, viewerId },
    }): Promise<MoveOptions | null> => {
      const row = await viewerLeague(db, viewerId, data.leagueId)
      return row ? moveOptions(getCloudflareEnv(), viewerId, row) : null
    },
  )

/** The Viewer's Big night cards, as `GET /api/v1/fantasy` has them. */
export const getBigNights = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<Array<BigNightView>> =>
    readBigNights({ db, env: getCloudflareEnv(), viewer }),
  )

/** Hide a Big night card, and its Player in that league for a week. */
export const dismissBigNight = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { id: string }) =>
    z.object({ id: bigNightIdInput }).parse(data),
  )
  .handler(({ data, context: { db, viewer } }) =>
    dismissBigNightAs({ db, viewer }, data.id),
  )

const MOVE = moveInput.extend({ leagueId: z.string().max(300) })

/**
 * Make a roster move the Viewer confirmed (docs/adr/0010): checked, kept,
 * and sent to ESPN once. The same move id never sends twice.
 */
export const makeMove = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof MOVE>) => MOVE.parse(data))
  .handler(
    async ({ data, context: { db, viewerId } }): Promise<FantasyMove> => {
      const env = getCloudflareEnv()
      const row = await viewerLeague(db, viewerId, data.leagueId)
      if (!row) throw new UserError('League not found.')
      const { leagueId: _, ...request } = data
      return sendMove(env, viewerId, row, request)
    },
  )

/**
 * The Viewer's Lineup now, read from ESPN; null outside ESPN. Quick lineup
 * picks from it (docs/adr/0019).
 */
export const getLineup = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { leagueId: string }) =>
    z.object({ leagueId: leagueIdInput }).parse(data),
  )
  .handler(
    async ({
      data,
      context: { db, viewerId },
    }): Promise<FantasyLineup | null> => {
      const row = await viewerLeague(db, viewerId, data.leagueId)
      return row ? readLineup(getCloudflareEnv(), viewerId, row) : null
    },
  )

const LINEUP = lineupChangeInput.extend({ leagueId: leagueIdInput })

/**
 * Set the Lineup the Viewer confirmed (docs/adr/0010, "Lineups"): checked
 * against ESPN's, kept, and sent once. The same id never sends twice.
 */
export const setLineup = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof LINEUP>) => LINEUP.parse(data))
  .handler(
    async ({ data, context: { db, viewerId } }): Promise<LineupChange> => {
      const row = await viewerLeague(db, viewerId, data.leagueId)
      if (!row) throw new UserError('League not found.')
      const { leagueId: _, ...request } = data
      return changeLineup(getCloudflareEnv(), viewerId, row, request)
    },
  )

/** How a change with no answer came out, once ESPN's roster says. */
export const getLineupChange = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { leagueId: string; changeId: string }) =>
    z
      .object({ leagueId: leagueIdInput, changeId: lineupChangeIdInput })
      .parse(data),
  )
  .handler(
    async ({
      data,
      context: { db, viewerId },
    }): Promise<LineupChange | null> => {
      const row = await viewerLeague(db, viewerId, data.leagueId)
      return row
        ? readLineupChange(getCloudflareEnv(), viewerId, row, data.changeId)
        : null
    },
  )

/**
 * A football points league's What-if standings: finished weeks not yet
 * kept are read from the provider now.
 */
export const getWhatIf = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { leagueId: string }) =>
    z.object({ leagueId: leagueIdInput }).parse(data),
  )
  .handler(
    async ({ data, context: { db, viewer } }): Promise<LeagueWhatIf | null> =>
      (await readLeagueWhatIf(
        { db, env: getCloudflareEnv(), viewer },
        data.leagueId,
      )) ?? null,
  )

/**
 * A league's History: every season its provider keeps, those complete
 * read once and kept, the one being played at most hourly.
 */
export const getLeagueHistory = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: { leagueId: string }) =>
    z.object({ leagueId: leagueIdInput }).parse(data),
  )
  .handler(
    async ({ data, context: { db, viewer } }): Promise<LeagueHistory | null> =>
      (await readLeagueHistory(
        { db, env: getCloudflareEnv(), viewer },
        data.leagueId,
      )) ?? null,
  )

export const getFantasy = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .handler(({ context: { db, viewer } }): Promise<Array<FantasyLeagueView>> =>
    readFantasyLeagues({ db, viewer }),
  )
