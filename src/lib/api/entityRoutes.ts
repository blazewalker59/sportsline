/**
 * `/api/v1` routes for the entity screens (docs/api-v1.md, "Entity
 * screens"): a Play, a Player, a Team, the Follows search and Alert levels.
 * Each runs the web's own read (or action) as the Viewer, the same plain
 * function its server function wraps (docs/adr/0013); ./v1 serves them
 * alongside its own routes, with the same auth, scopes, rate limit and
 * Idempotency-Key handling. Answers are described in ./entitySchemas.
 */

import { eq } from 'drizzle-orm'
import type { z } from 'zod'
import type { Device, TokenScope } from '@/lib/agents/tokens'
import type { ViewerContext } from '@/lib/viewer/context'
import type {
  openedGameSchema,
  playerScreenSchema,
  teamScreenSchema,
} from './entitySchemas'
import { UserError } from '@/lib/userError'
import { teams } from '@/lib/db/schema'
import { playDetailInput, readPlayDetail } from '@/lib/games/playDetail'
import {
  playerIdInput,
  playerPageInput,
  readPlayerDetail,
  readPlayerPage,
} from '@/lib/players/read'
import { readPlayerRosters } from '@/lib/fantasy/playerRosters'
import { readTeamPage, teamIdInput } from '@/lib/teams/read'
import { OpenTeamGameInput, openGame } from '@/lib/teams/games'
import { readStandings, standingsInput } from '@/lib/standings/read'
import {
  followablesSearchInput,
  leagueFollowablesInput,
  readFollowables,
  readLeagueFollowables,
} from '@/lib/viewer/followables'
import {
  alertLevelsInput,
  readAlertLevels,
  saveAlertLevels,
} from '@/lib/push/levels'
import {
  forgetPhone,
  phoneAlertsInput,
  phoneTokenInput,
  readPhoneAlerts,
  savePhone,
} from '@/lib/push/phones'
import {
  cardOf,
  forgetCardPhone,
  readCurrentCard,
  saveCardPhone,
  showCard,
  tellCard,
} from '@/lib/liveCard/phones'
import {
  cardIdInput,
  cardPhoneInput,
  cardRemovedInput,
  cardShowInput,
  cardStartTokenInput,
  cardUpdateTokenInput,
} from '@/lib/liveCard/schema'
import { readKalshiConnection, readPredictions } from '@/lib/kalshi/read'
import { readFantasyLeagues } from '@/lib/fantasy/read'
import { fantasyEntries, predictionsOn } from '@/lib/model/entityStakes'

/** Opening a Team's Game: the Team's League is the Game's. */
export const teamGameInput = OpenTeamGameInput.omit({ league: true })

/** What an entity route is given (a subset of ./v1's call). */
interface EntityCall {
  ctx: ViewerContext
  url: URL
  /** The path's captured segments, decoded. */
  params: Array<string>
  /** A POST's JSON body ({} when empty). */
  body: unknown
  /** The native app asking (null for a session or an Agent). */
  device: Device | null
  /** The iPhone app's build, when that's what's asking. */
  build: string | null
}

/** A route as ./v1 serves it. */
export interface EntityRoute {
  method: 'GET' | 'POST'
  pattern: RegExp
  scope: TokenScope
  handle: (call: EntityCall) => unknown
}

const get = (pattern: RegExp, handle: EntityRoute['handle']): EntityRoute => ({
  method: 'GET',
  pattern,
  scope: 'read',
  handle,
})

const found = <T>(value: T | null, what: string): T => {
  if (value === null) throw new UserError(`No such ${what}`, 404)
  return value
}

const param = (url: URL, name: string) =>
  url.searchParams.get(name) ?? undefined

export const ENTITY_ROUTES: Array<EntityRoute> = [
  // A Play: its Game and its Involved Players' lines (the web's Play sheet).
  get(/^\/plays\/([^/]+)$/, async ({ ctx, params: [playId] }) =>
    found(await readPlayDetail(ctx, playDetailInput.parse({ playId })), 'Play'),
  ),

  // A Player: the first load, a further page of Plays, the Source's detail.
  get(/^\/players\/([^/]+)$/, async ({ ctx, params: [playerId] }) =>
    found(
      await readPlayerScreen(ctx, playerIdInput.parse({ playerId })),
      'Player',
    ),
  ),
  get(/^\/players\/([^/]+)\/plays$/, async ({ ctx, url, params: [playerId] }) =>
    found(
      await readPlayerPage(
        ctx,
        playerPageInput.parse({ playerId, before: param(url, 'before') }),
      ),
      'Player',
    ),
  ),
  get(/^\/players\/([^/]+)\/detail$/, async ({ ctx, params: [playerId] }) =>
    found(
      await readPlayerDetail(ctx, playerIdInput.parse({ playerId })),
      'Player',
    ),
  ),

  // A Team, and opening one of its Games that isn't stored yet: a read of
  // the Source that stores the Game (and backfills it, if played), as the
  // web's Team page does before going to it.
  get(/^\/teams\/([^/]+)$/, async ({ ctx, params: [teamId] }) =>
    found(await readTeamScreen(ctx, teamIdInput.parse({ teamId })), 'Team'),
  ),
  get(
    /^\/teams\/([^/]+)\/games\/([^/]+)$/,
    async ({
      ctx,
      url,
      params: [teamId, sourceGameId],
    }): Promise<z.output<typeof openedGameSchema>> => {
      const { teamId: id } = teamIdInput.parse({ teamId })
      const team = await ctx.db
        .select({ league: teams.league })
        .from(teams)
        .where(eq(teams.id, id))
        .get()
      if (!team) throw new UserError('No such Team', 404)
      const game = teamGameInput.parse({
        sourceGameId,
        sportsDay: param(url, 'sportsDay'),
      })
      const opened = await openGame(
        ctx,
        { ...game, league: team.league },
        new Date(),
      )
      // Not found by its Source, or outside the days that can be opened.
      return found(opened, 'Game to open')
    },
  ),

  // A League's Standings.
  get(/^\/standings\/([^/]+)$/, ({ ctx, params: [league] }) =>
    readStandings(ctx, standingsInput.parse({ league })),
  ),

  // Follows to offer: a search, and the first-run picker's Teams.
  get(/^\/follows\/search$/, ({ ctx, url }) =>
    readFollowables(ctx, followablesSearchInput.parse({ q: param(url, 'q') })),
  ),
  get(/^\/follows\/teams$/, ({ ctx, url }) =>
    readLeagueFollowables(
      ctx,
      leagueFollowablesInput.parse({
        leagues: (param(url, 'leagues') ?? '')
          .split(',')
          .map((l) => l.trim())
          .filter(Boolean),
      }),
    ),
  ),

  // Alert levels: read, and change (the Viewer's own, like Follows).
  get(/^\/alerts$/, ({ ctx }) => readAlertLevels(ctx)),
  {
    method: 'POST',
    pattern: /^\/alerts$/,
    scope: 'account',
    handle: ({ ctx, body }) =>
      saveAlertLevels(ctx, alertLevelsInput.parse(body)),
  },

  // The iPhone's own Alerts (APNs): this phone's, by the token it signed in
  // with. Only a native app's token reaches the POSTs.
  get(/^\/alerts\/phone$/, ({ ctx, url, device }) =>
    readPhoneAlerts(
      ctx,
      device?.tokenId ?? null,
      phoneAlertsInput.parse({ environment: param(url, 'environment') }),
    ),
  ),
  {
    method: 'POST',
    pattern: /^\/alerts\/phone$/,
    scope: 'account',
    handle: ({ ctx, body, device }) =>
      savePhone(ctx, device!.tokenId, phoneTokenInput.parse(body)),
  },
  {
    method: 'POST',
    pattern: /^\/alerts\/phone\/remove$/,
    scope: 'account',
    handle: async ({ ctx, device }) => {
      // Its Live Activity goes with its Alerts: they're the fallback.
      await ctx.db.batch([
        forgetPhone(ctx.db, device!.tokenId),
        forgetCardPhone(ctx.db, device!.tokenId),
      ])
      await tellCard(ctx.env, ctx.viewer.id)
    },
  },

  // The iPhone's Live Activity (docs/adr/0017), this phone's only.
  get(/^\/live-activity$/, ({ ctx, url, device }) =>
    readCurrentCard(
      ctx,
      device?.tokenId ?? null,
      cardPhoneInput.parse({ environment: param(url, 'environment') }),
    ),
  ),
  {
    method: 'POST',
    pattern: /^\/live-activity\/phone$/,
    scope: 'account',
    handle: ({ ctx, body, device }) =>
      saveCardPhone(ctx, device!.tokenId, cardStartTokenInput.parse(body)),
  },
  {
    method: 'POST',
    pattern: /^\/live-activity\/show$/,
    scope: 'account',
    handle: ({ ctx, body, device }) =>
      showCard(ctx, device!.tokenId, cardShowInput.parse(body)),
  },
  {
    method: 'POST',
    pattern: /^\/live-activity\/phone\/remove$/,
    scope: 'account',
    handle: async ({ ctx, device }) => {
      await forgetCardPhone(ctx.db, device!.tokenId)
      await tellCard(ctx.env, ctx.viewer.id)
    },
  },
  {
    method: 'POST',
    pattern: /^\/live-activity\/cards\/([^/]+)$/,
    scope: 'account',
    handle: async ({ ctx, params: [cardId], body, device, build }) => {
      const id = cardIdInput.parse(cardId)
      const { updateToken } = cardUpdateTokenInput.parse(body)
      const wanted = await cardOf(ctx.env, ctx.viewer.id)?.confirm(
        ctx.viewer.id,
        device!.tokenId,
        id,
        updateToken,
        build,
      )
      if (!wanted) throw new UserError('That card is over: end it', 410)
    },
  },
  {
    method: 'POST',
    pattern: /^\/live-activity\/cards\/([^/]+)\/remove$/,
    scope: 'account',
    handle: async ({ ctx, params: [cardId], body, device, build }) => {
      const id = cardIdInput.parse(cardId)
      const { reason } = cardRemovedInput.parse(body)
      await cardOf(ctx.env, ctx.viewer.id)?.removed(
        ctx.viewer.id,
        device!.tokenId,
        id,
        reason,
        build,
      )
    },
  },
]

/** The Viewer's open Predictions, or none without a Kalshi link. */
async function openPredictions(ctx: ViewerContext) {
  return (await readKalshiConnection(ctx)) ? readPredictions(ctx) : []
}

/**
 * The Player screen's first load, as the web composes it: the Player and
 * their latest Plays (getPlayerPage), and the Viewer's Predictions and
 * Fantasy Matchups with them in (the screen's own filters, entityStakes).
 */
export async function readPlayerScreen(
  ctx: ViewerContext,
  data: z.output<typeof playerIdInput>,
): Promise<z.output<typeof playerScreenSchema> | null> {
  const [page, predictions, leagues, rosters] = await Promise.all([
    readPlayerPage(ctx, data),
    openPredictions(ctx),
    readFantasyLeagues(ctx),
    readPlayerRosters(ctx, data),
  ])
  if (!page) return null
  return {
    ...page,
    predictions: predictionsOn(predictions, { playerId: data.playerId }),
    fantasy: fantasyEntries(leagues, data.playerId),
    rosters,
  }
}

/** The Team page (getTeamPage) and the Viewer's Predictions on the Team. */
export async function readTeamScreen(
  ctx: ViewerContext,
  data: z.output<typeof teamIdInput>,
): Promise<z.output<typeof teamScreenSchema> | null> {
  const [page, predictions] = await Promise.all([
    readTeamPage(ctx, data),
    openPredictions(ctx),
  ])
  if (!page) return null
  return {
    ...page,
    predictions: predictionsOn(predictions, { teamId: data.teamId }),
  }
}
