/**
 * Live Activities are the owner's alone: the webhook resolves only for an
 * admin, and every settings read and write refuses anyone else.
 */

import { describe, expect, it } from 'vitest'
import type { ViewerContext } from '@/lib/viewer/context'
import { harkWebhookFor, mayUseLiveActivity } from '@/lib/liveActivity/settings'
import {
  readLiveActivity,
  saveLiveActivity,
  testLiveActivity,
} from '@/lib/liveActivity/read'
import { UserError } from '@/lib/userError'

const HOOK = 'https://hark.fyi/hooks/whk_abc'
const env = { ADMIN_EMAILS: 'Owner@Example.com', HARK_WEBHOOK_URL: HOOK }

describe('harkWebhookFor', () => {
  it('gives the owner their webhook', () => {
    expect(harkWebhookFor(env, { email: 'owner@example.com' })).toBe(HOOK)
  })

  it('gives anyone else nothing', () => {
    expect(harkWebhookFor(env, { email: 'friend@example.com' })).toBeNull()
    expect(harkWebhookFor(env, { email: null })).toBeNull()
  })

  it('gives nothing when the secret is missing or malformed', () => {
    expect(
      harkWebhookFor(
        { ADMIN_EMAILS: env.ADMIN_EMAILS },
        { email: 'owner@example.com' },
      ),
    ).toBeNull()
    expect(
      harkWebhookFor(
        { ...env, HARK_WEBHOOK_URL: 'http://hark.fyi/hooks/whk_abc' },
        { email: 'owner@example.com' },
      ),
    ).toBeNull()
  })

  it('lets only admins at the settings', () => {
    expect(mayUseLiveActivity(env, { email: 'owner@example.com' })).toBe(true)
    expect(mayUseLiveActivity(env, { email: 'friend@example.com' })).toBe(false)
  })
})

describe('the settings, for anyone but the owner', () => {
  // No database or Durable Object: the refusal comes first.
  const ctx = {
    db: null,
    env: { ...env, LIVE_ACTIVITY: null },
    viewer: {
      id: 'friend',
      name: 'F',
      image: null,
      email: 'friend@example.com',
    },
  } as unknown as ViewerContext

  it.each([
    ['read', () => readLiveActivity(ctx)],
    ['save', () => saveLiveActivity(ctx, { mode: 'auto', style: 'hero' })],
    ['test', () => testLiveActivity(ctx)],
  ])('%s is a 403', async (_name, call) => {
    const error = await call().catch((e: unknown) => e)
    expect(error).toBeInstanceOf(UserError)
    expect((error as UserError).status).toBe(403)
  })
})
