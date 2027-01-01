/**
 * What a Viewer sets about their Fantasy leagues: which are on, which offer
 * Who Has?, and their order. Shared by the web's server functions and
 * `/api/v1` (docs/adr/0013). Server only.
 */

import { and, eq } from 'drizzle-orm'
import { z } from 'zod'
import { readFantasyLeagues } from './read'
import type { fantasyLeagueSettingsSchema } from '@/lib/api/schemasExtras'
import type { ViewerContext } from '@/lib/viewer/context'
import { fantasyLeagues } from '@/lib/db/schema'
import { sealer } from '@/lib/sealed/keys'
import { UserError } from '@/lib/userError'

const id = z.string().min(1).max(300)
const once = (ids: ReadonlyArray<string>) => new Set(ids).size === ids.length

export const fantasyLeagueSettingsInput = z
  .object({
    /** Leagues to change; what's left out of one stays as it is. */
    leagues: z
      .array(
        z.object({
          id,
          enabled: z.boolean().optional(),
          whoHasEnabled: z.boolean().optional(),
        }),
      )
      .max(60)
      .refine((l) => once(l.map((x) => x.id)), 'Send each league once')
      .optional(),
    /** Ids, first to last; any left out follow, in the order they had. */
    order: z.array(id).max(60).refine(once, 'Send each league once').optional(),
  })
  .refine((v) => v.leagues !== undefined || v.order !== undefined, {
    message: 'Send leagues, order or both',
  })

export type FantasyLeagueSettings = z.output<typeof fantasyLeagueSettingsSchema>

/** Save them, all or nothing, and answer every league's settings in order. */
export async function saveFantasyLeagueSettings(
  ctx: Pick<ViewerContext, 'db' | 'viewer'>,
  input: z.output<typeof fantasyLeagueSettingsInput>,
): Promise<FantasyLeagueSettings> {
  const { db, viewer } = ctx
  const before = (await readFantasyLeagues(ctx)).map((l) => l.id)
  const mine = new Set(before)
  const { leagues = [], order } = input
  if ([...leagues.map((l) => l.id), ...(order ?? [])].some((x) => !mine.has(x)))
    throw new UserError('No such Fantasy league', 404)

  const s = await sealer(db, viewer.id)
  const update = (
    leagueId: string,
    set: Partial<typeof fantasyLeagues.$inferInsert>,
  ) =>
    db
      .update(fantasyLeagues)
      .set(set)
      .where(
        and(
          s.is(fantasyLeagues.id, leagueId),
          eq(fantasyLeagues.viewerId, viewer.id),
        ),
      )
  const placed = order && [
    ...order,
    ...before.filter((x) => !order.includes(x)),
  ]
  const [first, ...rest] = [
    ...leagues
      .filter((l) => l.enabled !== undefined || l.whoHasEnabled !== undefined)
      .map(({ id: leagueId, enabled, whoHasEnabled }) =>
        update(leagueId, {
          ...(enabled === undefined ? {} : { enabled }),
          ...(whoHasEnabled === undefined ? {} : { whoHasEnabled }),
        }),
      ),
    ...(placed ?? []).map((leagueId, position) =>
      update(leagueId, { position }),
    ),
  ]
  if (first) await db.batch([first, ...rest])
  return (await readFantasyLeagues(ctx)).map((l) => ({
    id: l.id,
    enabled: l.enabled,
    whoHasEnabled: l.whoHasEnabled,
  }))
}
