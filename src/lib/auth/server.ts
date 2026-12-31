/**
 * Better Auth server, configured as dreamteam: Google sign-in only, Drizzle
 * adapter on D1, plus a short-lived session cookie cache.
 */

// The minimal build leaves out Kysely (over 500 KB of the Worker), which
// Better Auth only needs for its built-in database dialects; the Drizzle
// adapter talks to D1 itself.
import { betterAuth } from 'better-auth/minimal'
import { drizzleAdapter } from 'better-auth/adapters/drizzle'
import { tanstackStartCookies } from 'better-auth/tanstack-start'
import { checkMayJoin } from './signUpList'
import type { CloudflareEnv } from '@/lib/db'
import { dbFromD1 } from '@/lib/db'
import * as schema from '@/lib/db/schema'

const noTokens = <T extends object>(account: T) => ({
  ...account,
  accessToken: null,
  refreshToken: null,
  idToken: null,
})

/** What a native Sign in with Apple needs (native/appleSignIn.ts). */
interface AppleApps {
  /** The apps' bundle ids: who Apple may have made the token for. */
  audience: Array<string>
  /** An email for an Apple ID we know, when its token has none. */
  knownEmail: (appleId: string) => Promise<string | null>
}

/**
 * `apple` only where the app's own Apple token has been checked for its age,
 * nonce and first use: without it, /api/auth takes no Apple token at all.
 */
export function getAuth(
  env: CloudflareEnv,
  baseURL?: string,
  apple?: AppleApps,
) {
  const db = dbFromD1(env.DB)
  return betterAuth({
    baseURL: baseURL ?? env.BETTER_AUTH_URL,
    secret: env.BETTER_AUTH_SECRET,
    database: drizzleAdapter(db, { provider: 'sqlite', schema }),
    socialProviders: {
      google: {
        clientId: env.GOOGLE_CLIENT_ID ?? '',
        clientSecret: env.GOOGLE_CLIENT_SECRET ?? '',
      },
      ...(apple && {
        apple: {
          clientId: apple.audience[0],
          clientSecret: '',
          audience: apple.audience,
          // Apple says a name once, and an app may never pass one on.
          mapProfileToUser: async (profile) => ({
            name: profile.name.trim() || 'Friend',
            email: profile.email || (await apple.knownEmail(profile.sub)),
          }),
        },
      }),
    },
    account: {
      accountLinking: {
        enabled: true,
        trustedProviders: ['google'],
      },
    },
    // Every server function checks the session; without a cache each check
    // is a D1 read. The signed session_data cookie answers instead for up to
    // a minute, after which the next check reads D1 and re-signs it.
    // The tradeoff is revocation: a session deleted in D1 (signed out on
    // another device, or revoked by hand) keeps working on a device holding
    // a fresh cache for up to that minute. Signing out on the device
    // itself clears both cookies at once. A minute keeps that window
    // short while sparing the reads a page's several server functions make.
    session: {
      cookieCache: { enabled: true, maxAge: 60 },
    },
    // Every way of making an account ends here, whichever client began it
    // (docs/adr/0023). Signing in to one that exists doesn't.
    databaseHooks: {
      user: { create: { before: (user) => checkMayJoin(env, db, user) } },
      // Who they are is all we want from Google: its tokens aren't kept.
      account: {
        create: { before: (row) => Promise.resolve({ data: noTokens(row) }) },
        update: { before: (row) => Promise.resolve({ data: noTokens(row) }) },
      },
    },
    // Lets a session check inside a server function set the refreshed
    // cookie on its response. Must stay the last plugin.
    plugins: [tanstackStartCookies()],
  })
}
