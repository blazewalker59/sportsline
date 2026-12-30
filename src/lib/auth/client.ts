/**
 * Better Auth browser client.
 *
 * baseURL defaults to the current origin, so the same client works in local
 * dev and production. Components start Google sign-in with
 * `signInWithGoogle` and sign out with `signOutClient`.
 */

import { createAuthClient } from 'better-auth/react'

const authClient = createAuthClient()

export const { signOut: signOutClient } = authClient

/**
 * Off to Google. A sign-in that fails comes back to the front door as
 * `/?error=…`, which says why (components/landing).
 */
export function signInWithGoogle(): void {
  void authClient.signIn.social({
    provider: 'google',
    callbackURL: '/',
    errorCallbackURL: '/',
  })
}
