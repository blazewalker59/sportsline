/**
 * Push failures (Web Push and APNs) in one delivery, gathered by kind (push service and
 * status) and reported once each: a push service refusing Alerts used to
 * drop them without a trace. Reported quietly; a kind that keeps
 * happening pushes the admins (reportError's `notifyAfter`). Server only.
 */

import { APNS_HOSTS, phoneOf } from './apns'
import type { OpsEnv } from '@/lib/ops/errors'
import type { PushFailure } from './webpush'
import { reportError } from '@/lib/ops/errors'

/** A kind of push failure pushes the admins once it's been seen this often. */
export const PUSH_FAILURES_BEFORE_NOTIFY = 5

export class PushFailures {
  private readonly kinds = new Map<string, PushFailure & { count: number }>()

  /** Note a refused push (pass as sendPush's `onFailed`). */
  readonly note = (failure: PushFailure): void => {
    const key = `${failure.service} ${failure.status} ${failure.reason}`
    const kind = this.kinds.get(key)
    if (kind) kind.count++
    else this.kinds.set(key, { ...failure, count: 1 })
  }

  /** A push that threw (a network failure) rather than being answered. */
  noteThrown(service: string): void {
    this.note({ status: 0, service })
  }

  get size(): number {
    return [...this.kinds.values()].reduce((n, k) => n + k.count, 0)
  }

  async report(
    env: OpsEnv,
    scope: string,
    context: Record<string, unknown> = {},
  ): Promise<void> {
    for (const k of this.kinds.values())
      await reportError(
        env,
        'push',
        new Error(
          `${k.service.startsWith('api.') ? 'APNs' : 'Web Push'} ${k.status === 0 ? 'network failure' : [k.status, k.reason].filter(Boolean).join(' ')} from ${k.service}`,
        ),
        { ...context, scope, count: k.count },
        { notifyAfter: PUSH_FAILURES_BEFORE_NOTIFY },
      )
    this.kinds.clear()
  }
}

/** The push service's host of an endpoint, for reports (never the path). */
export function pushService(endpoint: string): string {
  const phone = phoneOf(endpoint)
  if (phone) return APNS_HOSTS[phone.environment]
  try {
    return new URL(endpoint).host
  } catch {
    return 'unknown'
  }
}
