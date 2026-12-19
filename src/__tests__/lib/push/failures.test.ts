import { describe, expect, it, vi } from 'vitest'
import type { CloudflareEnv } from '@/lib/db'

const state = vi.hoisted(() => ({
  reports: [] as Array<{
    scope: string
    message: string
    context: Record<string, unknown>
    notifyAfter?: number
  }>,
}))

vi.mock('@/lib/ops/errors', () => ({
  reportError: (
    _env: unknown,
    scope: string,
    error: Error,
    context: Record<string, unknown>,
    options?: { notifyAfter?: number },
  ) => {
    state.reports.push({
      scope,
      message: error.message,
      context,
      notifyAfter: options?.notifyAfter,
    })
    return Promise.resolve()
  },
}))

describe('PushFailures', () => {
  it('reports each kind once a delivery, counted, and only pushes once it repeats', async () => {
    const { PushFailures, PUSH_FAILURES_BEFORE_NOTIFY, pushService } =
      await import('@/lib/push/failures')
    const failures = new PushFailures()
    failures.note({ status: 403, service: 'web.push.apple.com' })
    failures.note({ status: 403, service: 'web.push.apple.com' })
    failures.note({ status: 429, service: 'fcm.googleapis.com' })
    failures.noteThrown(pushService('https://web.push.apple.com/QH/secret'))
    expect(failures.size).toBe(4)
    await failures.report({} as CloudflareEnv, 'alerts', { gameId: 'g1' })
    expect(state.reports).toEqual([
      {
        scope: 'push',
        message: 'Web Push 403 from web.push.apple.com',
        context: { gameId: 'g1', scope: 'alerts', count: 2 },
        notifyAfter: PUSH_FAILURES_BEFORE_NOTIFY,
      },
      expect.objectContaining({
        message: 'Web Push 429 from fcm.googleapis.com',
      }),
      expect.objectContaining({
        message: 'Web Push network failure from web.push.apple.com',
      }),
    ])
    // Reported, then cleared: a second report adds nothing.
    state.reports = []
    await failures.report({} as CloudflareEnv, 'alerts')
    expect(state.reports).toEqual([])
    expect(pushService('not a url')).toBe('unknown')
  })
})
