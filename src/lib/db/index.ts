/// <reference types="@cloudflare/workers-types" />
/**
 * Cloudflare D1 access via Drizzle, and the Worker env.
 *
 * The bindings only exist inside the Worker. Server functions read them from
 * the per-request context the Worker entry (src/server.ts) sets up, the same
 * pattern as dreamteam (#64 there): the request runtime context omits
 * secrets, which Better Auth needs.
 */

import { AsyncLocalStorage } from 'node:async_hooks'
import { drizzle } from 'drizzle-orm/d1'
import * as schema from './schema'
import type { DrizzleD1Database } from 'drizzle-orm/d1'
import type { LiveGame } from '@/lib/live/LiveGame'
import type { LiveHub } from '@/lib/live/LiveHub'
import type { Scheduler } from '@/lib/live/Scheduler'
import type { ViewerSync } from '@/lib/live/ViewerSync'
import type { LiveCard } from '@/lib/liveCard/LiveCard'

/**
 * Bindings, public vars, and secrets on the Worker.
 *
 * Bindings (wrangler.jsonc; repeated under env.production, because Wrangler
 * does not inherit them): DB, LIVE_GAME, LIVE_HUB, SCHEDULER, VIEWER_SYNC,
 * LIVE_CARD.
 *
 * Public vars (wrangler.jsonc env.production.vars, not secrets):
 * CANONICAL_HOST, VAPID_PUBLIC_KEY, VAPID_SUBJECT.
 *
 * Secrets (`wrangler secret put <NAME> --env production`; names and local
 * placeholders in .env.example, copied to .dev.vars): BETTER_AUTH_SECRET,
 * BETTER_AUTH_URL, GOOGLE_CLIENT_ID, GOOGLE_CLIENT_SECRET,
 * KALSHI_ENCRYPTION_KEY, ESPN_ENCRYPTION_KEY, ROW_ENCRYPTION_KEY, SEAL_ROWS, ODDS_API_KEY, VAPID_PRIVATE_JWK,
 * OWNER_EMAILS, DEMO_SIGN_IN, APPLE_SIGN_IN_KEY_ID, APPLE_SIGN_IN_PRIVATE_KEY, APNS_KEY_ID, APNS_PRIVATE_KEY (and APNS_SANDBOX_… for builds from Xcode).
 */
export interface CloudflareEnv {
  DB: D1Database
  /** The reviewer's demo, apart from everyone's (docs/adr/0027). */
  DEMO_DB?: D1Database
  /** Every demo sign-in's requests together. */
  DEMO_LIMIT?: RateLimit
  /** `<user name>:<SHA-256 of the password>`. Unset: no demo. */
  DEMO_SIGN_IN?: string
  LIVE_GAME: DurableObjectNamespace<LiveGame>
  LIVE_HUB: DurableObjectNamespace<LiveHub>
  SCHEDULER: DurableObjectNamespace<Scheduler>
  VIEWER_SYNC: DurableObjectNamespace<ViewerSync>
  LIVE_CARD: DurableObjectNamespace<LiveCard>
  BETTER_AUTH_SECRET?: string
  BETTER_AUTH_URL?: string
  GOOGLE_CLIENT_ID?: string
  GOOGLE_CLIENT_SECRET?: string
  /** Web Push (Alerts): public key (also sent to browsers) and private JWK. */
  VAPID_PUBLIC_KEY?: string
  VAPID_PRIVATE_JWK?: string
  /** Contact for push services, an https: or mailto: URL. */
  VAPID_SUBJECT?: string
  /**
   * iPhone Alerts: an APNs key's ID and its .p8 file's text, for production
   * (TestFlight, the App Store) and sandbox (Xcode). Unset: no iPhone Alerts.
   */
  APNS_KEY_ID?: string
  APNS_PRIVATE_KEY?: string
  APNS_SANDBOX_KEY_ID?: string
  APNS_SANDBOX_PRIVATE_KEY?: string
  /** Production's one host; every other host redirects to it. Unset locally. */
  CANONICAL_HOST?: string
  /** The iPhone apps' IDs, `<Team ID>.<bundle id>` (native/appleAppSite.ts). */
  IOS_APP_IDS?: string
  /** Limits phone sign-ins per address (src/lib/native/connect.ts). */
  SIGN_IN_LIMIT?: RateLimit
  /** `on` to take the iPhone app's Sign in with Apple (docs/adr/0026). */
  APPLE_SIGN_IN?: string
  /**
   * A Sign in with Apple key's ID and its .p8 file's text: to tell Apple when
   * an account is deleted. Unset: signing in works, and Apple isn't told.
   */
  APPLE_SIGN_IN_KEY_ID?: string
  APPLE_SIGN_IN_PRIVATE_KEY?: string
  /** 32 bytes, base64: seals Viewers' Kalshi keys (docs/adr/0003). */
  KALSHI_ENCRYPTION_KEY?: string
  /**
   * 32 bytes, base64: wraps the key each person's rows are sealed with
   * (docs/adr/0028). Lost, every sealed row is lost: the owner keeps a copy.
   */
  ROW_ENCRYPTION_KEY?: string
  /** The one before it, while it's being changed. */
  ROW_ENCRYPTION_KEY_OLD?: string
  /** `yes`: clear the plain copies kept from before (sealed/rollout.ts). */
  CLEAR_PLAIN_ROWS?: string
  /** Whose rows to seal: `owner`, `everyone` or `undo` (sealed/rollout.ts). */
  SEAL_ROWS?: string
  /** `on` to offer Kalshi's own sign-in to apps (docs/adr/0022). */
  KALSHI_SIGN_IN?: string
  /** Sports with Big night cards, "basketball,football"; empty: none (docs/adr/0021). */
  BIG_NIGHT_SPORTS?: string
  /** 32 bytes, base64: seals Viewers' ESPN session cookies (docs/adr/0004). */
  ESPN_ENCRYPTION_KEY?: string
  /** The Odds API key: sharp books' prices for Sharp picks (docs/adr/0006). */
  ODDS_API_KEY?: string
  /** Emails (comma-separated) who see the admin screen and get error pushes. */
  OWNER_EMAILS?: string
  /** The same, from before it was a secret (ops/errors.ts, adminEmails). */
  ADMIN_EMAILS?: string
}

export type Database = DrizzleD1Database<typeof schema>

export interface ServerRequestContext {
  headers: Headers
  env: CloudflareEnv
}

export const serverRequestContext =
  new AsyncLocalStorage<ServerRequestContext>()

/** Read the Cloudflare env inside a request. Server-only. */
export function getCloudflareEnv(): CloudflareEnv {
  const env = serverRequestContext.getStore()?.env
  if (!env?.DB) {
    throw new Error(
      'Cloudflare env is not available. This must run in server code on Cloudflare Workers.',
    )
  }
  return env
}

export function dbFromD1(d1: D1Database): Database {
  return drizzle(d1, { schema })
}

/** A Drizzle client bound to the current request's D1 database. */
export function getDb(): Database {
  return dbFromD1(getCloudflareEnv().DB)
}
