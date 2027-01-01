/**
 * Deleting an account (docs/adr/0024), over /api/v1 on the real migrations.
 * Two people have a row in every table there is; one leaves. Nothing with
 * their id or email may be left anywhere, and nothing of the other's may
 * change. A new table is covered the day it's added. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'

const state = vi.hoisted(() => ({ db: null as unknown }))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))

type Sqlite = Awaited<ReturnType<typeof sqliteDb>>['sqlite']
interface Column {
  name: string
  type: string
  notnull: number
  pk: number
}

const ANA = 'anaQ7xV2mK9'
const BEN = 'benT4wL8pR3'
const emailOf = (id: string) => `${id.toLowerCase()}@example.com`

/** Tables that name a Viewer with no foreign key: how each one does. */
const NAMED: Record<string, (id: string) => Record<string, string>> = {
  sign_up_list: (id) => ({ key: emailOf(id), email: emailOf(id) }),
  verification: (id) => ({
    id: `v-${id.length}-${id === ANA ? 1 : 2}`,
    identifier: `kalshi-key:${id}`,
  }),
  live_activity_switch: (id) => ({ viewer_id: id }),
  lineup_alert_switch: (id) => ({ viewer_id: id }),
  alert_marks: (id) => ({ key: `leg:${id}~KXNBA:0` }),
  job_runs: (id) => ({ name: `espn:${id}` }),
  error_events: (id) => ({
    fingerprint: `api:oops ${id === ANA ? 1 : 2}`,
    context: JSON.stringify({ viewerId: id }),
  }),
}

// Its made-up rows aren't ones the app could have written, so they can't be
// sealed: sealed/rollout.test.ts deletes an account whose rows are.
describe.skipIf(!isBun || process.env.SEALED_ROWS)(
  'deleting an account',
  () => {
    let sqlite: Sqlite
    let env: CloudflareEnv
    let told: Array<string>
    let down = false

    const rows = (sql: string) => sqlite.query(sql).all() as Array<any>
    const tables = () =>
      rows(
        `SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'`,
      ).map((r) => r.name as string)

    /** A row in every table: each person's in theirs, one in the shared. */
    function fill(): Array<string> {
      const parents = (t: string) =>
        rows(`PRAGMA foreign_key_list("${t}")`) as Array<{
          table: string
          from: string
          to: string
        }>
      const isTheirs = (t: string): boolean =>
        t === 'user' ||
        t in NAMED ||
        parents(t).some((p) => p.table !== t && isTheirs(p.table))
      const made = new Set<string>()
      const make = (t: string) => {
        if (made.has(t)) return
        made.add(t)
        const fks = parents(t)
        for (const p of fks) make(p.table)
        const columns = rows(`PRAGMA table_info("${t}")`) as Array<Column>
        for (const who of isTheirs(t) ? [ANA, BEN] : ['shared']) {
          const named = NAMED[t]?.(who) ?? {}
          const values = columns.map((c) => {
            if (c.name in named) return named[c.name]
            const fk = fks.find((p) => p.from === c.name)
            if (fk) {
              const owner = isTheirs(fk.table) ? who : 'shared'
              return fk.table === 'user' ? owner : `${owner}~${fk.table}`
            }
            if (t === 'user' && c.name === 'id') return who
            if (t === 'user' && c.name === 'email') return emailOf(who)
            if (/int|real|num/i.test(c.type)) return 1
            if (c.name === 'scopes') return '["read"]'
            if (c.name === 'found') return '{"profile":"read"}'
            // Only what's said above names anyone in these.
            if (t in NAMED) return 'x'
            return c.name === 'id' ? `${who}~${t}` : `${who}~${t}.${c.name}`
          })
          sqlite
            .prepare(
              `INSERT INTO "${t}" (${columns.map((c) => `"${c.name}"`).join()}) VALUES (${values.map(() => '?').join()})`,
            )
            .run(...(values as Array<string>))
        }
      }
      tables().forEach(make)
      return tables().filter(isTheirs)
    }

    const dump = () =>
      Object.fromEntries(
        tables().map((t) => [
          t,
          rows(`SELECT * FROM "${t}"`).map((r) => JSON.stringify(r)),
        ]),
      )
    const mentions = (all: Record<string, Array<string>>, id: string) =>
      Object.entries(all).flatMap(([t, list]) =>
        list.some((r) => r.toLowerCase().includes(id.toLowerCase())) ? [t] : [],
      )

    const ask = async (token: string, path: string, body?: unknown) => {
      const { serveApiV1 } = await import('@/lib/api/v1')
      return serveApiV1(
        new Request(`https://sportsline.dev/api/v1${path}`, {
          method: body === undefined ? 'GET' : 'POST',
          headers: {
            authorization: `Bearer ${token}`,
            'idempotency-key': 'the-same-key',
          },
          body: body === undefined ? undefined : JSON.stringify(body),
        }),
        env,
      )
    }
    const tokenFor = async (
      who: string,
      kind: 'device' | 'agent' = 'device',
    ) => {
      const { createToken } = await import('@/lib/agents/tokens')
      return (
        await createToken(
          state.db as never,
          who,
          'iPhone',
          [],
          new Date(),
          kind,
        )
      ).token
    }

    beforeEach(async () => {
      const opened = await sqliteDb()
      state.db = opened.db
      sqlite = opened.sqlite
      sqlite.run('PRAGMA foreign_keys = ON')
      told = []
      down = false
      const say = (what: string) => {
        told.push(what)
        return down ? Promise.reject(new Error('down')) : Promise.resolve()
      }
      const named = (what: string, methods: (id: string) => object) => ({
        idFromName: (id: string) => id,
        get: (id: string) => ({
          hitRate: () => 0,
          ...methods(`${what} ${id}`),
        }),
      })
      env = {
        DB: {},
        VIEWER_SYNC: named('sync', (n) => ({ forget: () => say(n) })),
        LIVE_CARD: named('card', (n) => ({ forget: () => say(n) })),
        LIVE_HUB: named('hub', () => ({
          hangUp: (w: { viewerId: string }) => say(`sockets ${w.viewerId}`),
        })),
      } as unknown as CloudflareEnv
      vi.stubGlobal('fetch', () =>
        Promise.reject(new Error('unexpected network fetch')),
      )
      vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    })
    afterEach(() => {
      vi.unstubAllGlobals()
      vi.restoreAllMocks()
    })

    it('leaves nothing of theirs, and all of everyone else’s', async () => {
      const theirs = fill()
      const token = await tokenFor(ANA)
      const before = dump()
      expect(mentions(before, ANA).sort()).toEqual(theirs.sort())

      expect(
        (await ask(token, '/account/delete', { confirm: 'delete' })).status,
      ).toBe(204)

      const after = dump()
      expect(mentions(after, ANA)).toEqual([])
      for (const [t, list] of Object.entries(before))
        expect(
          after[t].filter((r) => !r.includes('oops 1')),
          t,
        ).toEqual(
          list.filter((r) => !r.toLowerCase().includes(ANA.toLowerCase())),
        )
      expect(told.sort()).toEqual(
        [`card ${ANA}`, `sockets ${ANA}`, `sync ${ANA}`].sort(),
      )
    })

    it('ends every sign-in at once, so a retry’s 401 means it worked', async () => {
      fill()
      const [phone, mac] = [await tokenFor(ANA), await tokenFor(ANA)]
      const ben = await tokenFor(BEN)
      await ask(phone, '/account/delete', { confirm: 'delete' })
      expect(
        (await ask(phone, '/account/delete', { confirm: 'delete' })).status,
      ).toBe(401)
      expect((await ask(mac, '/connections')).status).toBe(401)
      expect((await ask(ben, '/connections')).status).toBe(200)
    })

    it('does nothing without the word, or for an Agent', async () => {
      fill()
      const token = await tokenFor(ANA)
      expect((await ask(token, '/account/delete', {})).status).toBe(400)
      const agent = await tokenFor(ANA, 'agent')
      expect(
        (await ask(agent, '/account/delete', { confirm: 'delete' })).status,
      ).toBe(403)
      expect(rows(`SELECT id FROM user WHERE id = '${ANA}'`)).toHaveLength(1)
      expect(told).toEqual([])
    })

    it('is done even when nothing it tells answers', async () => {
      fill()
      down = true
      const token = await tokenFor(ANA)
      expect(
        (await ask(token, '/account/delete', { confirm: 'delete' })).status,
      ).toBe(204)
      expect(mentions(dump(), ANA)).toEqual([])
    })
  },
)
