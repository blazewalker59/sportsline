/**
 * Adding a league by its link, for one that discovery missed: the web's
 * form and `POST /api/v1/connections/leagues`. The league is read before
 * anything is stored, so one that can't be leaves nothing behind. Server
 * only.
 */

import { eq } from 'drizzle-orm'
import { z } from 'zod'
import { EspnError } from './client'
import { leagueFromUrl } from './discovery'
import { myTeamId } from './matchup'
import {
  SleeperError,
  league as sleeperLeague,
  rosters as sleeperRosters,
} from './sleeper/client'
import { myRoster } from './sleeper/read'
import { sleeperLeagueRowId, syncAccount as syncSleeper } from './sleeper/sync'
import { seasonOf } from './sports'
import { leagueRowId, loadSession, readSeason, syncLeague } from './sync'
import type { ViewerContext } from '@/lib/viewer/context'
import { fantasyLeagues, sleeperAccounts } from '@/lib/db/schema'
import { reportError } from '@/lib/ops/errors'
import { sealer } from '@/lib/sealed/keys'
import { TryAgain, UserError } from '@/lib/userError'

type Ctx = Pick<ViewerContext, 'db' | 'env' | 'viewer'>
type NewLeague = typeof fantasyLeagues.$inferInsert

/** A link, or the message one was shared in. */
export const leagueAddInput = z.object({ url: z.string().trim().max(1000) })

export async function addLeagueAs(
  ctx: Ctx,
  { url }: z.output<typeof leagueAddInput>,
): Promise<void> {
  const sleeperId = /sleeper\.(?:com|app)\/leagues\/(\d+)/i.exec(url)?.[1]
  if (sleeperId) return addSleeper(ctx, sleeperId)
  const link = leagueFromUrl(url)
  if (!link)
    throw new UserError(
      'That isn’t a league’s link. Copy one from ESPN (it has leagueId= in it) or Sleeper (sleeper.com/leagues/…).',
    )
  return addEspn(ctx, link)
}

/**
 * Store it, switched on; one already there keeps everything else. Looked
 * for in every form its id has, as it may be being sealed (docs/adr/0028).
 */
async function keep({ db, viewer }: Ctx, row: NewLeague) {
  const s = await sealer(db, viewer.id)
  const its = s.is(fantasyLeagues.id, row.id)
  const had = await db
    .update(fantasyLeagues)
    .set({ enabled: true })
    .where(its)
    .returning({ id: fantasyLeagues.id })
  if (had.length === 0)
    await db
      .insert(fantasyLeagues)
      .values(s.row(fantasyLeagues, row))
      .onConflictDoUpdate({ target: fantasyLeagues.id, set: { enabled: true } })
  return s.open(
    fantasyLeagues,
    (await db.select().from(fantasyLeagues).where(its).get())!,
  )
}

async function addEspn(
  ctx: Ctx,
  link: NonNullable<ReturnType<typeof leagueFromUrl>>,
): Promise<void> {
  const { db, env, viewer } = ctx
  const session = await loadSession(env, viewer.id)
  if (!session) throw new UserError('Connect ESPN first.')
  const { sport, leagueId } = link
  const now = new Date()
  const read = await readSeason(session, {
    sport,
    leagueId,
    season: seasonOf(sport, now),
  }).catch((error: unknown) => {
    const status = error instanceof EspnError ? error.status : null
    if (status === 401)
      throw new UserError(
        'ESPN won’t show that league to the account you connected. If you’re in it, you’re signed in to a different ESPN account.',
      )
    if (status === 404)
      throw new UserError('ESPN has no such league this season.')
    throw new TryAgain('ESPN didn’t answer. Try again in a moment.')
  })
  const teamId = myTeamId(read.league, session.swid)
  if (teamId === null)
    throw new UserError(
      'The ESPN account you connected has no team in that league. If you do, connect ESPN again with the account it’s on.',
    )
  const row = await keep(ctx, {
    id: leagueRowId(viewer.id, sport, leagueId),
    viewerId: viewer.id,
    sport,
    leagueId,
    season: read.season,
    teamId,
    name: read.league.settings?.name ?? `League ${leagueId}`,
    enabled: true,
    updatedAt: now.toISOString(),
  })
  // It's theirs and it's kept: the next sync tries again what this can't.
  await syncLeague(db, session, row, read).catch((error: unknown) =>
    reportError(env, 'espn', error, { step: 'add-league' }),
  )
}

async function addSleeper(ctx: Ctx, leagueId: string): Promise<void> {
  const { db, env, viewer } = ctx
  const s = await sealer(db, viewer.id)
  const account = s.maybe(
    sleeperAccounts,
    await db
      .select({
        viewerId: sleeperAccounts.viewerId,
        userId: sleeperAccounts.userId,
      })
      .from(sleeperAccounts)
      .where(eq(sleeperAccounts.viewerId, viewer.id))
      .get(),
  )
  if (!account) throw new UserError('Connect Sleeper first.')
  const [league, teams] = await Promise.all([
    sleeperLeague(leagueId),
    sleeperRosters(leagueId),
  ]).catch((error: unknown) => {
    if (error instanceof SleeperError && error.status === 404)
      throw new UserError('Sleeper has no such league.')
    throw new TryAgain('Sleeper didn’t answer. Try again in a moment.')
  })
  // Its "no such league" can be an empty answer.
  if (!(league as unknown)) throw new UserError('Sleeper has no such league.')
  if (league.sport && league.sport !== 'nfl')
    throw new UserError('Only Sleeper’s NFL leagues can be added.')
  if (!myRoster(teams, account.userId))
    throw new UserError(
      'The Sleeper account you connected has no team in that league.',
    )
  await keep(ctx, {
    id: sleeperLeagueRowId(viewer.id, leagueId),
    viewerId: viewer.id,
    sport: 'football',
    provider: 'sleeper',
    leagueId,
    season: Number(league.season ?? new Date().getUTCFullYear()),
    name: league.name ?? `League ${leagueId}`,
    updatedAt: new Date().toISOString(),
  })
  await syncSleeper(env, viewer.id).catch((error: unknown) =>
    reportError(env, 'sleeper', error, { step: 'add-league' }),
  )
}
