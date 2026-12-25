/**
 * Errors a server function means the Viewer to see. A UserError's message
 * is written for them and safe to show; anything else a server function
 * throws is reported and reaches the client as a generic message
 * (`safeErrors`, src/lib/viewer/middleware.ts).
 *
 * Start sends any other Error as its message alone, so these cross through
 * a serialization adapter (src/start.ts) and arrive as the same classes.
 * Shared: no server code.
 */

import { createSerializationAdapter } from '@tanstack/react-router'

export class UserError extends Error {
  /** HTTP-style: 400 for a request we can't do, 401 for signed out. */
  readonly status: number
  constructor(message: string, status = 400) {
    super(message)
    this.name = 'UserError'
    this.status = status
  }
}

/**
 * A money action refused because the market moved under it: the price
 * shown is gone or its quote ran out (docs/adr/0012). Nothing was sent.
 * The web shows the message; `/api/v1` answers 409 with the code.
 */
export class PriceConflict extends UserError {
  readonly code: 'price_moved' | 'quote_expired'
  constructor(message: string, code: 'price_moved' | 'quote_expired') {
    super(message, 409)
    this.name = 'PriceConflict'
    this.code = code
  }
}

/**
 * A roster move that would no longer land when the Viewer was shown: a
 * Game started, or the day turned over (docs/adr/0010). Nothing was sent.
 * The web shows the message; `/api/v1` answers 409 with the new day.
 */
export class LandingChanged extends UserError {
  constructor(
    message: string,
    readonly landsOn: { period: number; date: string | null; isNow: boolean },
  ) {
    super(message, 409)
    this.name = 'LandingChanged'
  }
}

/**
 * A lineup change refused because ESPN's lineup isn't the one shown any
 * more: a Player locked, or someone changed slot (docs/adr/0010). Nothing
 * was sent. `/api/v1` answers 409 with the code.
 */
export class LineupConflict extends UserError {
  constructor(
    message: string,
    readonly code: 'player_locked' | 'lineup_changed',
  ) {
    super(message, 409)
    this.name = 'LineupConflict'
  }
}

/**
 * Nothing was done because something upstream (Kalshi, ESPN) didn't answer,
 * or another step is still on its way: the same request may well work in
 * a moment. The web shows the message; `/api/v1` answers it as any other
 * refusal (400) but doesn't keep it for its Idempotency-Key, so a retry
 * with the same key runs again (docs/api-v1.md).
 */
export class TryAgain extends UserError {
  constructor(message: string) {
    super(message, 400)
    this.name = 'TryAgain'
  }
}

/** Asked again too soon: how long to wait. `/api/v1` answers 429. */
export class TooSoon extends TryAgain {
  constructor(readonly seconds: number) {
    super(`That was just refreshed. Try again in ${seconds} seconds.`)
    this.name = 'TooSoon'
  }
}

/** The session is missing or over: a 401, which shows the Landing. */
export class SignInRequired extends UserError {
  constructor() {
    super('Sign in required', 401)
    this.name = 'SignInRequired'
  }
}

export function isSignInRequired(error: unknown): error is SignInRequired {
  return error instanceof SignInRequired
}

/** What a server function says when it can't say what went wrong. */
export const GENERIC_MESSAGE = 'Something went wrong. Try again.'

export const userErrorAdapter = createSerializationAdapter({
  key: 'sportsline-user-error',
  test: (value): value is UserError => value instanceof UserError,
  toSerializable: (error) => ({
    message: error.message,
    status: error.status,
    // The new day, for a Lineup change to be confirmed again on.
    landsOn: error instanceof LandingChanged ? error.landsOn : null,
  }),
  fromSerializable: ({ message, status, landsOn }) =>
    status === 401
      ? new SignInRequired()
      : landsOn
        ? new LandingChanged(message, landsOn)
        : new UserError(message, status),
})
