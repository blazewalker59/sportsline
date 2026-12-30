/**
 * Who may make an account (docs/adr/0023): the owner, and anyone whose
 * email is on their list (`sign_up_list`), which they edit on the admin
 * screen. Checked where an account is made (./server), so it holds for the
 * web, the iPhone, the Mac and anything else that signs in. Accounts that
 * exist are never checked. Server only.
 */

import { APIError } from 'better-auth/api'
import { asc, count, eq } from 'drizzle-orm'
import { z } from 'zod'
import type { CloudflareEnv, Database } from '@/lib/db'
import { signUpList, user } from '@/lib/db/schema'
import { isAdmin } from '@/lib/ops/errors'
import { UserError } from '@/lib/userError'

/** What a refused sign-in comes back with, as `?error=`. */
export const NOT_INVITED = 'not_invited'

/** More than a couple of friends; a bound on a mistake. */
const MOST = 200

/**
 * An email as the list compares it: no spaces, lower case, and for Gmail
 * no dots or `+tag`, which Google delivers to the same person. Null when
 * it isn't one. An address Apple made up to hide someone's own is one like
 * any other: it stays the same for this app, so it's listed as it is. Plain ASCII only, as isAdmin has it: other letters can
 * lower-case into it and pass for someone else's.
 */
export function listedEmail(email: string): string | null {
  const plain = email.replace(/\s+/g, '').toLowerCase()
  const m =
    /^([\x21-\x3f\x41-\x7e]{1,64})@([a-z0-9.-]{1,253}\.[a-z]{2,})$/.exec(plain)
  if (!m || !/^[\x21-\x7e\s]+$/.test(email)) return null
  const [, name, host] = m
  if (host !== 'gmail.com' && host !== 'googlemail.com') return plain
  const mailbox = name.split('+', 1)[0].replaceAll('.', '')
  return mailbox ? `${mailbox}@gmail.com` : null
}

export async function mayJoin(
  env: Pick<CloudflareEnv, 'ADMIN_EMAILS'>,
  db: Database,
  who: { email: string; emailVerified: boolean },
): Promise<boolean> {
  // An address nobody has proven is theirs is nobody's.
  if (!who.emailVerified) return false
  if (isAdmin(env, who.email)) return true
  const key = listedEmail(who.email)
  if (!key) return false
  const row = await db
    .select({ key: signUpList.key })
    .from(signUpList)
    .where(eq(signUpList.key, key))
    .get()
  return row !== undefined
}

/** Better Auth's word before it makes an account: throwing makes none. */
export async function checkMayJoin(
  env: Pick<CloudflareEnv, 'ADMIN_EMAILS'>,
  db: Database,
  who: { email: string; emailVerified: boolean },
): Promise<void> {
  if (await mayJoin(env, db, who)) return
  throw new APIError('FORBIDDEN', {
    code: NOT_INVITED,
    message: 'Not on the sign-up list',
  })
}

// ─── The owner's edits (ops/server.ts, behind ownerMiddleware) ──────────────

export const listEmailInput = z.object({ email: z.string().max(320) })

export interface ListedFriend {
  email: string
  /** Has an account already: taking them off doesn't close it. */
  joined: boolean
}

export async function readSignUpList(
  db: Database,
): Promise<Array<ListedFriend>> {
  const [rows, accounts] = await Promise.all([
    db.select().from(signUpList).orderBy(asc(signUpList.addedAt)),
    db.select({ email: user.email }).from(user),
  ])
  const joined = new Set(accounts.map((a) => listedEmail(a.email)))
  return rows.map((r) => ({ email: r.email, joined: joined.has(r.key) }))
}

export async function addToSignUpList(
  db: Database,
  { email }: z.output<typeof listEmailInput>,
  now = new Date(),
): Promise<Array<ListedFriend>> {
  const key = listedEmail(email)
  if (!key) throw new UserError('That doesn’t look like an email address.')
  const [{ n }] = await db.select({ n: count() }).from(signUpList)
  if (n >= MOST) throw new UserError('The list is full.')
  await db
    .insert(signUpList)
    .values({
      key,
      email: email.replace(/\s+/g, ''),
      addedAt: now.toISOString(),
    })
    .onConflictDoNothing()
  return readSignUpList(db)
}

export async function removeFromSignUpList(
  db: Database,
  { email }: z.output<typeof listEmailInput>,
): Promise<Array<ListedFriend>> {
  const key = listedEmail(email)
  if (key) await db.delete(signUpList).where(eq(signUpList.key, key))
  return readSignUpList(db)
}
