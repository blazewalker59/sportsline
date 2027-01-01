/**
 * Whose key opens whose rows (docs/adr/0028). Each person has a data key,
 * kept in D1 wrapped by ROW_ENCRYPTION_KEY, a Worker secret of its own.
 * Losing the secret loses every sealed row, so the owner keeps a copy.
 * Server only.
 */

import { eq, inArray } from 'drizzle-orm'
import { Keys, keyId, newKey, secretKey, unwrapKey, wrapKey } from './cipher'
import { PLAIN, SealedError, Sealer } from './sealer'
import { SHARED } from './tables'
import type { Held, RowState } from './sealer'
import type { CloudflareEnv, Database } from '@/lib/db'
import { dataKeys } from '@/lib/db/schema'

type KeyRow = typeof dataKeys.$inferSelect

interface Vault {
  /** The secret keys are wrapped with, then the one before it, if any. */
  secrets: Array<Buffer>
  from: string
  /**
   * People whose rows aren't on the move: all sealed, all plain, or with no
   * key (null). A move waits twice SETTLED_MS after a key is made, and again
   * before it's done (./rollout.ts), so none of these is ever acted on late.
   */
  settled: Map<string, { held: Held | null; at: number }>
}

/**
 * The secret goes with the database it's for, not with the code: the
 * reviewer's demo has its own database and none of the Worker's secrets
 * (docs/adr/0027), and this keeps it so.
 */
const vaults = new WeakMap<object, Vault>()

/** Looked at again after this long, in case rows were taken back out. */
export const SETTLED_MS = 60_000

type SealingEnv = Pick<
  CloudflareEnv,
  'DB' | 'ROW_ENCRYPTION_KEY' | 'ROW_ENCRYPTION_KEY_OLD' | 'SEAL_ROWS'
>

/**
 * Call wherever the Worker is entered: a request, a Durable Object. Never
 * throws: a secret that's lost while rows are sealed stops what reads them
 * (and keeps it from writing plain ones), not the whole site.
 */
export function registerSealing(env: SealingEnv): void {
  const from = [
    env.ROW_ENCRYPTION_KEY,
    env.ROW_ENCRYPTION_KEY_OLD,
    env.SEAL_ROWS,
  ].join('|')
  if (!(env.DB as unknown) || vaults.get(env.DB)?.from === from) return
  if (!env.ROW_ENCRYPTION_KEY && !env.SEAL_ROWS) {
    vaults.delete(env.DB)
    return
  }
  let secrets: Array<Buffer> = []
  try {
    secrets = [env.ROW_ENCRYPTION_KEY, env.ROW_ENCRYPTION_KEY_OLD].flatMap(
      (s) => (s ? [secretKey(s)] : []),
    )
  } catch {
    console.error('[sealed] ROW_ENCRYPTION_KEY isn’t 32 bytes, base64')
  }
  vaults.set(env.DB, { secrets, from, settled: new Map() })
}

const vaultOf = (db: Database): Vault | undefined =>
  vaults.get((db as unknown as { $client: object }).$client)

/** Is there a secret to seal this database's rows with? */
export const canSeal = (db: Database): boolean =>
  (vaultOf(db)?.secrets.length ?? 0) > 0

function held(vault: Vault, row: KeyRow): Held {
  const secret = vault.secrets.find((s) => keyId(s) === row.keyId)
  if (!secret) throw new SealedError('A data key is under another secret')
  return {
    keys: new Keys(row.owner, unwrapKey(secret, row.owner, row.wrapped)),
    state: row.state,
  }
}

/**
 * For reading and writing these people's rows, and the shared markets.
 * `everyone`: for work across people, by what they have. Looked up once a
 * minute unless rows are on the move, but for `everyone`, which always is.
 */
export async function sealer(
  db: Database,
  who: string | ReadonlyArray<string> | 'everyone',
): Promise<Sealer> {
  const vault = vaultOf(db)
  if (!vault) return PLAIN
  if (vault.secrets.length === 0)
    throw new SealedError('ROW_ENCRYPTION_KEY is missing')
  const now = Date.now()
  const out = new Map<string, Held>()
  let missing: Array<string> | null = null
  if (who !== 'everyone') {
    missing = []
    for (const owner of new Set([
      SHARED,
      ...(typeof who === 'string' ? [who] : who),
    ])) {
      const known = vault.settled.get(owner)
      if (!known || now - known.at >= SETTLED_MS) missing.push(owner)
      else if (known.held) out.set(owner, known.held)
    }
    if (missing.length === 0) return new Sealer(out)
  }
  const rows =
    missing === null || missing.length > 80
      ? await db.select().from(dataKeys)
      : await db.select().from(dataKeys).where(inArray(dataKeys.owner, missing))
  for (const row of rows) {
    const known = vault.settled.get(row.owner)
    const h = known?.held?.state === row.state ? known.held : held(vault, row)
    out.set(row.owner, h)
    if (row.state === 'sealed' || row.state === 'plain')
      vault.settled.set(row.owner, { held: h, at: now })
    else vault.settled.delete(row.owner)
  }
  for (const owner of missing ?? [])
    if (!out.has(owner)) vault.settled.set(owner, { held: null, at: now })
  return new Sealer(out)
}

/** Someone's state and when it began, or null: they have no key. */
export async function stateOf(
  db: Database,
  owner: string,
): Promise<{ state: RowState; since: string } | null> {
  const row = await db
    .select({ state: dataKeys.state, since: dataKeys.updatedAt })
    .from(dataKeys)
    .where(eq(dataKeys.owner, owner))
    .get()
  return row ?? null
}

/** Say where someone's rows are, making their key if they have none. */
export async function setState(
  db: Database,
  owner: string,
  state: RowState,
): Promise<void> {
  const vault = vaultOf(db)
  if (!vault?.secrets.length) throw new Error('ROW_ENCRYPTION_KEY is not set')
  const at = new Date().toISOString()
  // A key is never replaced: two at once keep the first's.
  await db
    .insert(dataKeys)
    .values({
      owner,
      wrapped: wrapKey(vault.secrets[0], owner, newKey()),
      keyId: keyId(vault.secrets[0]),
      state,
      createdAt: at,
      updatedAt: at,
    })
    .onConflictDoUpdate({
      target: dataKeys.owner,
      set: { state, updatedAt: at },
    })
  vault.settled.delete(owner)
}

/**
 * After changing the secret: wrap every data key with the new one. People's
 * rows aren't touched. Returns how many are still under another secret.
 */
export async function rewrapKeys(db: Database): Promise<number> {
  const vault = vaultOf(db)
  if (!vault?.secrets.length) throw new Error('ROW_ENCRYPTION_KEY is not set')
  const [now] = vault.secrets
  let left = 0
  for (const row of await db.select().from(dataKeys)) {
    if (row.keyId === keyId(now)) continue
    const was = vault.secrets.find((s) => keyId(s) === row.keyId)
    if (!was) {
      left++
      continue
    }
    await db
      .update(dataKeys)
      .set({
        wrapped: wrapKey(
          now,
          row.owner,
          unwrapKey(was, row.owner, row.wrapped),
        ),
        keyId: keyId(now),
        updatedAt: new Date().toISOString(),
      })
      .where(eq(dataKeys.owner, row.owner))
  }
  return left
}
