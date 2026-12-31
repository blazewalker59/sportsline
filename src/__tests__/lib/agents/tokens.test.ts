import { describe, expect, it } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { Database } from '@/lib/db'
import {
  UNUSED_DEVICE_MS,
  bearerToken,
  createToken,
  endUnusedDevices,
  hashToken,
  newToken,
  verifyToken,
} from '@/lib/agents/tokens'

describe('API tokens', () => {
  it('are long, random and URL-safe', () => {
    const a = newToken()
    expect(a).toMatch(/^sl_[A-Za-z0-9_-]{43}$/)
    expect(newToken()).not.toBe(a)
  })

  it('are stored as their SHA-256', async () => {
    expect(await hashToken('sl_abc')).toBe(await hashToken('sl_abc'))
    expect(await hashToken('sl_abc')).toMatch(/^[0-9a-f]{64}$/)
    expect(await hashToken('sl_abc')).not.toBe(await hashToken('sl_abd'))
  })

  it('come only from a Bearer header with our prefix', () => {
    expect(bearerToken('Bearer sl_abc')).toBe('sl_abc')
    expect(bearerToken('bearer   sl_abc')).toBe('sl_abc')
    expect(bearerToken('Bearer xyz')).toBeNull()
    expect(bearerToken('Basic sl_abc')).toBeNull()
    expect(bearerToken(null)).toBeNull()
  })
})

describe.skipIf(!isBun)('a sign-in nobody uses', () => {
  const day = 86_400_000
  const made = new Date('2026-10-02T00:00:00.000Z')
  const after = (days: number) => new Date(made.getTime() + days * day)

  async function open() {
    const { sqlite, db } = await sqliteDb()
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0)",
    )
    const make = async (kind: 'device' | 'agent') =>
      (
        await createToken(
          db as unknown as Database,
          'u1',
          'iPhone',
          [],
          made,
          kind,
        )
      ).token
    return { sqlite, db: db as unknown as Database, make }
  }

  it('ends after 180 days, and never while it’s used', async () => {
    const { db, make } = await open()
    expect(UNUSED_DEVICE_MS).toBe(180 * day)
    const [used, unused, agent] = [
      await make('device'),
      await make('device'),
      await make('agent'),
    ]
    for (let d = 170; d < 900; d += 170)
      expect(await verifyToken(db, used, after(d)), String(d)).not.toBeNull()
    expect(await verifyToken(db, unused, after(181))).toBeNull()
    // An Agent's is the Viewer's to end, on the Agents page.
    expect(await verifyToken(db, agent, after(400))).not.toBeNull()
  })

  it('takes its phone’s Alerts with it', async () => {
    const { sqlite, db, make } = await open()
    const used = await make('device')
    await make('device')
    sqlite.run(
      "INSERT INTO push_subscriptions (endpoint,viewer_id,p256dh,auth,created_at,token_id) SELECT 'apns:' || id,'u1','','','',id FROM api_tokens",
    )
    await verifyToken(db, used, after(100))
    expect(await endUnusedDevices(db, after(181))).toEqual(['u1'])
    expect(
      sqlite.query('SELECT count(*) n FROM push_subscriptions').get(),
    ).toEqual({ n: 1 })
    expect(await verifyToken(db, used, after(181))).not.toBeNull()
    expect(await endUnusedDevices(db, after(181))).toEqual([])
  })
})
