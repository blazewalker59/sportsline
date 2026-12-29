/**
 * Who uses Sportsline and how, for the admin screen (docs/adr/0018): usage
 * only, from what's already recorded. Each query names the few columns it
 * reads, so nothing about what anyone holds, follows or plays, no secret
 * and no address can reach the page. Times leave here as calendar days.
 * Server only.
 */

import { sql } from 'drizzle-orm'
import type { Database } from '@/lib/db'
import { dayOf, shiftDay } from '@/lib/time/format'

/** Accounts read at a time, newest first. */
export const ACCOUNTS_PAGE = 50
/** Weeks of sign-ups drawn. */
export const SIGN_UP_WEEKS = 12

const DAY_MS = 86_400_000

/** A connection: none, working, or failing to sync. */
export type Connection = 'none' | 'ok' | 'failing'

/** An account. Each day is the last one it was seen on; null is never. */
export interface AccountUsage {
  name: string
  email: string
  joined: string
  active: string | null
  clients: Record<'web' | 'mac' | 'iphone' | 'agents', string | null>
  connections: Record<'kalshi' | 'espn' | 'sleeper', Connection>
  alerts: boolean
}

export interface AccountsPage {
  /** The calendar day it is where the days were counted. */
  today: string
  accounts: Array<AccountUsage>
  /** Where the next page starts, if there is one. */
  next: number | null
}

export interface UsageTotals {
  accounts: number
  /** Signed up in the last 30 days. */
  joined: number
  /** Seen in the last 7 and 30 days, on the web, a Mac or an iPhone. */
  active7: number
  active30: number
  /** Sign-ups a week, oldest first; `from` is the week's first day. */
  weeks: Array<{ from: string; count: number }>
}

/**
 * A web session someone used. Signing in to the Mac or iPhone app goes
 * through a browser and leaves a session nobody opened the web app with:
 * one never refreshed, with an app's token made just after it.
 */
const webSession = sql`not (
  s.updated_at - s.created_at < 60000 and exists (
    select 1 from api_tokens d
    where d.viewer_id = s.user_id and d.kind = 'device'
      and unixepoch(d.created_at) * 1000
        between s.created_at - 1000 and s.created_at + 900000))`

/** Only the iPhone app signs in as "iPhone", or registers a phone. */
const isPhone = sql`(t.name like 'iPhone%'
  or exists (select 1 from push_subscriptions p where p.token_id = t.id)
  or exists (select 1 from live_activity_phones l where l.token_id = t.id))`

/** One provider's state for the account `u`, by its row and its sync job. */
const connection = (table: string, job: string) => sql`(
  select case when a.status = 'error'
      or (j.last_error_at is not null
        and j.last_error_at > coalesce(j.last_ok_at, ''))
    then 'failing' else 'ok' end
  from ${sql.raw(table)} a
  left join job_runs j on j.name = ${sql.raw(`'${job}:'`)} || u.id
  where a.viewer_id = u.id)`

interface AccountRow {
  at: number
  name: string
  email: string
  joined: number
  web: number | null
  read: string | null
  mac: string | null
  iphone: string | null
  agents: string | null
  kalshi: 'ok' | 'failing' | null
  espn: 'ok' | 'failing' | null
  sleeper: 'ok' | 'failing' | null
  alerts: number
}

/**
 * A page of accounts, newest first. Walks `user` by rowid (the order they
 * signed up in), then looks each up by index: the cost is the page's, not
 * the number of accounts'.
 */
export async function readAccounts(
  db: Database,
  { before, timeZone }: { before?: number; timeZone: string },
  now = Date.now(),
): Promise<AccountsPage> {
  const rows = await db.all<AccountRow>(sql`
    select u.rowid as at, u.name, u.email, u.created_at as joined,
      (select max(s.updated_at) from session s
        where s.user_id = u.id and ${webSession}) as web,
      (select r.updated_at from read_markers r
        where r.viewer_id = u.id) as read,
      (select max(t.last_used_at) from api_tokens t
        where t.viewer_id = u.id and t.kind = 'device'
          and not ${isPhone}) as mac,
      (select max(t.last_used_at) from api_tokens t
        where t.viewer_id = u.id and t.kind = 'device'
          and ${isPhone}) as iphone,
      (select max(t.last_used_at) from api_tokens t
        where t.viewer_id = u.id and t.kind = 'agent') as agents,
      ${connection('kalshi_accounts', 'kalshiPositions')} as kalshi,
      ${connection('espn_accounts', 'espn')} as espn,
      ${connection('sleeper_accounts', 'sleeper')} as sleeper,
      (exists (select 1 from push_subscriptions p where p.viewer_id = u.id)
        and not exists (select 1 from alert_settings e
          where e.viewer_id = u.id and e.following = 'off'
            and e.predictions = 'off' and e.fantasy = 'off')) as alerts
    from user u
    where u.rowid < ${before ?? Number.MAX_SAFE_INTEGER}
    order by u.rowid desc
    limit ${ACCOUNTS_PAGE + 1}`)
  const day = (at: number | string | null) =>
    at === null ? null : dayOf(at, timeZone)
  const page = rows.slice(0, ACCOUNTS_PAGE)
  return {
    today: dayOf(now, timeZone),
    accounts: page.map((r) => {
      const web = day(r.web)
      const mac = day(r.mac)
      const iphone = day(r.iphone)
      // An Agent runs by itself, so it doesn't say its owner was here.
      const seen = [web, mac, iphone, day(r.read)].filter((d) => d !== null)
      return {
        name: r.name,
        email: r.email,
        joined: dayOf(r.joined, timeZone),
        active: seen.sort().at(-1) ?? null,
        clients: { web, mac, iphone, agents: day(r.agents) },
        connections: {
          kalshi: r.kalshi ?? 'none',
          espn: r.espn ?? 'none',
          sleeper: r.sleeper ?? 'none',
        },
        alerts: r.alerts === 1,
      }
    }),
    next: rows.length > ACCOUNTS_PAGE ? page[page.length - 1].at : null,
  }
}

/**
 * The totals. These do read every account (its row, sessions, Read Marker
 * and app tokens), so they're asked for once a visit, never polled.
 */
export async function readTotals(
  db: Database,
  { timeZone }: { timeZone: string },
  now = Date.now(),
): Promise<UsageTotals> {
  const since = (days: number) => now - days * DAY_MS
  const iso = (days: number) => new Date(since(days)).toISOString()
  const [[totals], [active], joined] = await Promise.all([
    db.all<{ accounts: number; joined: number }>(sql`
      select count(*) as accounts,
        coalesce(sum(created_at >= ${since(30)}), 0) as joined
      from user`),
    db.all<{ active7: number; active30: number }>(sql`
      select coalesce(sum(week), 0) as active7, count(*) as active30 from (
        select id, max(week) as week from (
          select s.user_id as id, s.updated_at >= ${since(7)} as week
            from session s
            where s.updated_at >= ${since(30)} and ${webSession}
          union all
          select viewer_id, updated_at >= ${iso(7)} from read_markers
            where updated_at >= ${iso(30)}
          union all
          select viewer_id, last_used_at >= ${iso(7)} from api_tokens
            where kind = 'device' and last_used_at >= ${iso(30)}
        ) group by id)`),
    db.all<{ at: number }>(sql`
      select created_at as at from user
      where created_at >= ${since(SIGN_UP_WEEKS * 7 + 1)}`),
  ])
  const today = dayOf(now, timeZone)
  const weeks = Array.from({ length: SIGN_UP_WEEKS }, (_, i) => ({
    from: shiftDay(today, -7 * (SIGN_UP_WEEKS - i) + 1),
    count: 0,
  }))
  for (const { at } of joined) {
    const day = dayOf(at, timeZone)
    const week = weeks.filter((w) => w.from <= day).at(-1)
    if (week) week.count++
  }
  return {
    accounts: totals.accounts,
    joined: totals.joined,
    active7: active.active7,
    active30: active.active30,
    weeks,
  }
}
