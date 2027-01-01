/**
 * Adding a league by its link beside rows that are plain, being sealed or
 * sealed (docs/adr/0028), and `espn_accounts.found` arriving after they
 * were. Bun only.
 */

import { readFileSync } from 'node:fs'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { people } from '../../helpers/madeUpPeople'
import { isBun } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv, Database } from '@/lib/db'
import { espnAccounts, fantasyLeagues } from '@/lib/db/schema'
import { addLeagueAs } from '@/lib/fantasy/addLeague'
import { discover, leagueRowId, loadSession } from '@/lib/fantasy/sync'
import { seal } from '@/lib/kalshi/vault'
import { sealer, setState } from '@/lib/sealed/keys'
import { check, sealAll } from '@/lib/sealed/move'

const state = vi.hoisted(() => ({ db: null as unknown }))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))

const SWID = '{0D3C2B1A-1111-2222-3333-444455556666}'
const KEY = Buffer.alloc(32, 5).toString('base64')
const env = { DB: {}, ESPN_ENCRYPTION_KEY: KEY } as unknown as CloudflareEnv
const url = 'https://fantasy.espn.com/football/league/join?leagueId=4242'
const ID = leagueRowId('ann', 'football', '4242')

async function ann() {
  const { db, sqlite } = (await people()) as unknown as {
    db: Database
    sqlite: { run: (sql: string) => void }
  }
  state.db = db
  const [swid, s2] = await Promise.all([
    seal(KEY, SWID, { purpose: 'espn-swid', viewerId: 'ann' }),
    seal(KEY, 'A'.repeat(60), { purpose: 'espn-s2', viewerId: 'ann' }),
  ])
  await db.delete(espnAccounts)
  await db.insert(espnAccounts).values({
    viewerId: 'ann',
    swidCiphertext: swid.ciphertext,
    swidIv: swid.iv,
    s2Ciphertext: s2.ciphertext,
    s2Iv: s2.iv,
    status: 'ok',
    connectedAt: '2027-01-01T00:00:00Z',
  })
  vi.stubGlobal('fetch', (input: string) =>
    Promise.resolve(
      Response.json(
        input.startsWith('https://fan.api')
          ? { preferences: [] }
          : {
              settings: { name: 'Made Up' },
              teams: [{ id: 4, name: 'Mine', owners: [SWID] }],
              schedule: [],
            },
      ),
    ),
  )
  const s = async () => sealer(db, 'ann')
  const leagues = async () =>
    (await s())
      .opened(fantasyLeagues, await db.select().from(fantasyLeagues))
      .filter((l) => l.id === ID)
  return { db, sqlite, leagues, add: () => addLeagueAs(ctx(db), { url }) }
}
const ctx = (db: Database) => ({ db, env, viewer: { id: 'ann' } as never })

describe.skipIf(!isBun || process.env.SEALED_ROWS)(
  'a league by its link, while rows are sealed',
  () => {
    afterEach(() => vi.unstubAllGlobals())

    it('is added once, and readable, before, during and after', async () => {
      for (const when of ['plain', 'moving', 'sealed'] as const) {
        const { db, leagues, add } = await ann()
        if (when === 'moving') await setState(db, 'ann', 'moving')
        if (when === 'sealed') await sealAll(db, 'ann')
        await add()
        await add()
        expect(await leagues(), when).toMatchObject([
          { leagueId: '4242', name: 'Made Up', teamId: 4, enabled: true },
        ])
        await sealAll(db, 'ann')
        expect(await leagues(), when).toMatchObject([{ name: 'Made Up' }])
        expect((await check(db, 'ann')).plain, when).toBe(0)
      }
    })

    it('stays switched on when it was there, off, as the move began', async () => {
      const { db, leagues, add } = await ann()
      await add()
      await db.update(fantasyLeagues).set({ enabled: false })
      await setState(db, 'ann', 'moving')
      await add()
      await sealAll(db, 'ann')
      expect(await leagues()).toMatchObject([{ enabled: true }])
    })

    it('takes the new column after the rows were sealed', async () => {
      const { db, sqlite, leagues, add } = await ann()
      await add()
      sqlite.run('ALTER TABLE espn_accounts DROP COLUMN found')
      await sealAll(db, 'ann')
      sqlite.run(readFileSync('drizzle/0055_espn_found.sql', 'utf8'))
      expect(await leagues()).toMatchObject([{ name: 'Made Up' }])
      await discover(db, 'ann', (await loadSession(env, 'ann'))!)
      const row = await db.select().from(espnAccounts).get()
      expect(row?.found).toMatchObject({ profile: 'read', known: 0 })
      expect((await check(db, 'ann')).unopened).toBe(0)
    })
  },
)
