/**
 * The admin screen's reads, for the owner only (docs/adr/0018), and the
 * browser's error reports (docs/adr/0005).
 */

import { createServerFn } from '@tanstack/react-start'
import { and, count, desc, eq, gte } from 'drizzle-orm'
import { z } from 'zod'
import { ownerMiddleware } from './access'
import { fingerprintOf, messageOf, reportError } from './errors'
import { isFailing, isStale } from './jobs'
import { redactDetails, redactMessage } from './redact'
import { readAccounts, readTotals } from './usage'
import type { Database } from '@/lib/db'
import {
  addToSignUpList,
  listEmailInput,
  readSignUpList,
  removeFromSignUpList,
} from '@/lib/auth/signUpList'
import { viewerMiddleware } from '@/lib/viewer/middleware'
import { getCloudflareEnv } from '@/lib/db'
import { errorEvents, jobRuns } from '@/lib/db/schema'
import { requestTimeZone } from '@/lib/time/requestTimeZone'

export type { ListedFriend } from '@/lib/auth/signUpList'
export type { AccountUsage, AccountsPage, UsageTotals } from './usage'

export interface JobView {
  /** Global jobs by name; the per-Viewer ones as one row a task. */
  name: string
  state: 'ok' | 'failing' | 'stale'
  /** How many run it, and how many of those aren't working. */
  viewers: number | null
  troubled: number
  lastOkAt: string | null
  lastError: string | null
  lastDurationMs: number | null
  runs: number
  failures: number
}

export interface ErrorView {
  scope: string
  message: string
  count: number
  firstAt: string
  lastAt: string
  details: string | null
}

export interface OpsHealth {
  jobs: Array<JobView>
  /** The latest kinds of error. */
  errors: Array<ErrorView>
  /** Kinds of error seen in the last 24 hours, and those of a refused Alert. */
  errorKinds: number
  alertKinds: number
  /** Sockets open to the LiveHub; null if it didn't answer. */
  sockets: number | null
}

/** The jobs run for each Viewer (`task:viewerId`, live/ViewerSync.ts). */
const VIEWER_TASKS = [
  'kalshiPrices',
  'kalshiPositions',
  'espn',
  'sleeper',
  'trades',
]

type JobRow = Omit<JobView, 'state' | 'viewers' | 'troubled'> & {
  everyMs: number
  lastStartedAt: string | null
  lastErrorAt: string | null
}

/** Job rows as the page lists them: never whose a Viewer's job is. */
function jobViews(rows: Array<JobRow>): Array<JobView> {
  const byName = new Map<string, Array<JobRow>>()
  for (const row of rows) {
    const task = row.name.split(':')[0]
    const name = VIEWER_TASKS.includes(task) ? task : row.name
    byName.set(name, [...(byName.get(name) ?? []), row])
  }
  const order = { stale: 0, failing: 1, ok: 2 }
  return [...byName]
    .map(([name, runs]): JobView => {
      const stateOf = (r: JobRow) =>
        isStale(r) ? 'stale' : isFailing(r) ? 'failing' : 'ok'
      const worst = runs.reduce((a, b) =>
        order[stateOf(b)] < order[stateOf(a)] ? b : a,
      )
      const state = stateOf(worst)
      const total = (of: (r: JobRow) => number) =>
        runs.reduce((n, r) => n + of(r), 0)
      return {
        name,
        state,
        viewers: VIEWER_TASKS.includes(name) ? runs.length : null,
        troubled: runs.filter((r) => stateOf(r) !== 'ok').length,
        lastOkAt: worst.lastOkAt,
        lastError:
          state !== 'ok' && worst.lastError
            ? redactMessage(worst.lastError)
            : null,
        lastDurationMs: worst.lastDurationMs,
        runs: total((r) => r.runs),
        failures: total((r) => r.failures),
      }
    })
    .sort(
      (a, b) => order[a.state] - order[b.state] || a.name.localeCompare(b.name),
    )
}

/** Accounts counted by the owner's own calendar. */
const timeZone = () => requestTimeZone() ?? 'America/New_York'

/** The totals; the page's own check too, since only the owner gets them. */
export const getUsageTotals = createServerFn({ method: 'GET' })
  .middleware([ownerMiddleware])
  .handler(({ context: { db } }) => readTotals(db, { timeZone: timeZone() }))

export const getAccounts = createServerFn({ method: 'GET' })
  .middleware([ownerMiddleware])
  .validator((data: { before?: number }) =>
    z.object({ before: z.number().int().positive().optional() }).parse(data),
  )
  .handler(({ data, context: { db } }) =>
    readAccounts(db, { before: data.before, timeZone: timeZone() }),
  )

// ─── The sign-up list (docs/adr/0023): all the screen can change ────────────

export const getSignUpList = createServerFn({ method: 'GET' })
  .middleware([ownerMiddleware])
  .handler(({ context: { db } }) => readSignUpList(db))

export const addSignUp = createServerFn({ method: 'POST' })
  .middleware([ownerMiddleware])
  .validator((data: { email: string }) => listEmailInput.parse(data))
  .handler(({ data, context: { db } }) => addToSignUpList(db, data))

export const removeSignUp = createServerFn({ method: 'POST' })
  .middleware([ownerMiddleware])
  .validator((data: { email: string }) => listEmailInput.parse(data))
  .handler(({ data, context: { db } }) => removeFromSignUpList(db, data))

export const getOpsHealth = createServerFn({ method: 'GET' })
  .middleware([ownerMiddleware])
  .handler(async ({ context: { db, env } }): Promise<OpsHealth> => {
    const dayAgo = new Date(Date.now() - 86_400_000).toISOString()
    const [jobs, errors, kinds, sockets] = await Promise.all([
      db.select().from(jobRuns),
      db.select().from(errorEvents).orderBy(desc(errorEvents.lastAt)).limit(30),
      db
        .select({ scope: errorEvents.scope, n: count() })
        .from(errorEvents)
        .where(gte(errorEvents.lastAt, dayAgo))
        .groupBy(errorEvents.scope),
      env.LIVE_HUB.get(env.LIVE_HUB.idFromName('global'))
        .openSockets()
        .catch(() => null),
    ])
    return {
      jobs: jobViews(jobs),
      errors: errors.map((e) => ({
        scope: e.scope,
        message: redactMessage(e.message),
        count: e.count,
        firstAt: e.firstAt,
        lastAt: e.lastAt,
        details: redactDetails(e.context),
      })),
      errorKinds: kinds.reduce((total, k) => total + k.n, 0),
      alertKinds: kinds.find((k) => k.scope === 'push')?.n ?? 0,
      sockets,
    }
  })

/** Browser errors this isolate has taken per Viewer this minute: a cheap
 * first filter, before D1 is asked. */
const recent = new Map<string, { minute: number; count: number }>()
const PER_MINUTE = 10

/** Each kind of browser error is recorded at most this often. */
const KIND_EVERY_MS = 60_000
/** New kinds of browser error recorded per hour, across every Viewer. */
const NEW_KINDS_PER_HOUR = 30

/**
 * Whether to record a browser error, bounded across isolates by what
 * error_events already holds: a kind seen in the last minute only adds to
 * its count's story once a minute, and new kinds stop once an hour has
 * brought plenty (a flood of made-up messages can't fill the table, or
 * page the admins, without end).
 */
async function worthRecording(
  db: Database,
  fingerprint: string,
  now: number,
): Promise<boolean> {
  const seen = await db
    .select({ lastAt: errorEvents.lastAt })
    .from(errorEvents)
    .where(eq(errorEvents.fingerprint, fingerprint))
    .get()
  if (seen) return now - Date.parse(seen.lastAt) >= KIND_EVERY_MS
  const [fresh] = await db
    .select({ n: count() })
    .from(errorEvents)
    .where(
      and(
        eq(errorEvents.scope, 'client'),
        gte(errorEvents.firstAt, new Date(now - 3_600_000).toISOString()),
      ),
    )
  return fresh.n < NEW_KINDS_PER_HOUR
}

/** A crash or unhandled failure in the browser, reported to the same place. */
export const reportClientError = createServerFn({ method: 'POST' })
  .middleware([viewerMiddleware])
  .validator(
    (data: { message: string; stack?: string; path?: string; kind?: string }) =>
      z
        .object({
          message: z.string().max(1000),
          stack: z.string().max(4000).optional(),
          path: z.string().max(400).optional(),
          kind: z.string().max(40).optional(),
        })
        .parse(data),
  )
  .handler(async ({ data, context: { viewer, db } }) => {
    const now = Date.now()
    const minute = Math.floor(now / 60_000)
    const seen = recent.get(viewer.id)
    const taken = seen?.minute === minute ? seen.count + 1 : 1
    recent.set(viewer.id, { minute, count: taken })
    if (taken > PER_MINUTE) return
    const error = new Error(data.message)
    if (data.stack) error.stack = data.stack
    // As reportError groups it.
    const kind = fingerprintOf('client', messageOf(error).slice(0, 500))
    if (!(await worthRecording(db, kind, now))) return
    await reportError(getCloudflareEnv(), 'client', error, {
      viewerId: viewer.id,
      path: data.path,
      kind: data.kind,
    })
  })
