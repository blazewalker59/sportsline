/**
 * Viewer-owned data (CONTEXT.md, "Viewer"): Follows and the Read Marker.
 *
 * D1 has no row-level security, so every read and write here is scoped by
 * the session's user id from `viewerMiddleware`, the same pattern as
 * dreamteam's `withUser`.
 */

import { createServerFn } from '@tanstack/react-start'
import { z } from 'zod'
import { optionalViewerMiddleware, viewerMiddleware } from './middleware'
import { readViewerState } from './read'
import {
  followInput,
  leagueSettingsInput,
  readMarkerInput,
  setFollow as saveFollow,
  setLeagueSettings as saveLeagueSettings,
  setPriceDisplay as savePriceDisplay,
  markRead as saveReadMarker,
} from './actions'
import { deleteAccount, deleteAccountInput } from './deleteAccount'
import {
  followablesSearchInput,
  leagueFollowablesInput,
  readFollowables,
  readLeagueFollowables,
} from './followables'
import type { Followable } from './followables'
import type { FollowEntry, ViewerState } from './read'
import type { LeagueSettings } from '@/lib/model/leagues'
import { getCloudflareEnv } from '@/lib/db'
import { ownerAsking } from '@/lib/ops/owner'
import { isAdmin } from '@/lib/ops/errors'
import { DEFAULT_LEAGUE_SETTINGS } from '@/lib/model/leagues'
import { markFirstRunDone } from '@/lib/viewer/prefs'

export type { FollowEntry, ViewerState } from './read'

// The read itself lives in ./read, shared with /api/v1 (docs/adr/0013).
/** The session check itself: signed out is an answer here, not an error. */
export const getViewerState = createServerFn({ method: 'GET' })
  .middleware([optionalViewerMiddleware])
  .handler(async ({ context: { viewer, db } }): Promise<ViewerState> => {
    if (!viewer)
      return {
        viewer: null,
        follows: [],
        readAt: null,
        leagues: DEFAULT_LEAGUE_SETTINGS,
      }
    const env = getCloudflareEnv()
    const state = await readViewerState({ db, env, viewer })
    // Only for an email on the list is it worth reading the session afresh.
    if (!isAdmin(env, viewer.email) || !(await ownerAsking())) return state
    return { ...state, isAdmin: true }
  })

/** Delete the account, and everything kept about them (./deleteAccount). */
export const deleteMyAccount = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { confirm: string }) => deleteAccountInput.parse(data))
  .handler(({ context: { db, viewer } }) =>
    deleteAccount({ db, env: getCloudflareEnv(), viewer }),
  )

/** Skip the first-run Follow picker; it isn't offered again, on any device. */
export const dismissFirstRun = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .handler(async ({ context: { db, viewerId } }) => {
    await markFirstRunDone(db, viewerId)
  })

/** Show Kalshi prices as cents or as a payout multiplier, everywhere. */
export const setPriceDisplay = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: { display: string }) =>
    z.object({ display: z.enum(['cents', 'multiplier']) }).parse(data),
  )
  .handler(async ({ data, context: { db, viewer } }) => {
    const saved = await savePriceDisplay(
      { db, viewer },
      { priceDisplay: data.display },
    )
    return saved.priceDisplay
  })

/** Save how the Viewer arranges Leagues; returns the normalized settings. */
export const setLeagueSettings = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof leagueSettingsInput>) =>
    leagueSettingsInput.parse(data),
  )
  .handler(({ data, context: { db, viewer } }): Promise<LeagueSettings> =>
    saveLeagueSettings({ db, env: getCloudflareEnv(), viewer }, data),
  )

// The writes live in ./actions, shared with /api/v1 (docs/adr/0013).
export const setFollow = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof followInput>) => followInput.parse(data))
  .handler(({ data, context: { db, viewer } }): Promise<Array<FollowEntry>> =>
    saveFollow({ db, env: getCloudflareEnv(), viewer }, data),
  )

/** Move the Read Marker forward (never back): see ./actions. */
export const markRead = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof readMarkerInput>) =>
    readMarkerInput.parse(data),
  )
  .handler(({ data, context: { db, viewer } }) =>
    saveReadMarker({ db, env: getCloudflareEnv(), viewer }, data),
  )

export type { Followable } from './followables'

// The searches live in ./followables, shared with /api/v1 (docs/adr/0013).
/** Teams and Players whose name matches, for the Follows search box. */
export const searchFollowables = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof followablesSearchInput>) =>
    followablesSearchInput.parse(data),
  )
  .handler(({ data, context: { db } }): Promise<Array<Followable>> =>
    readFollowables({ db }, data),
  )

/** Every Team in these Leagues, by name, for the first-run Follow picker. */
export const leagueFollowables = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof leagueFollowablesInput>) =>
    leagueFollowablesInput.parse(data),
  )
  .handler(({ data, context: { db } }): Promise<Array<Followable>> =>
    readLeagueFollowables({ db }, data),
  )
