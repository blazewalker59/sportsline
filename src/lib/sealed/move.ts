/**
 * Sealing the rows somebody already has, and taking them back out
 * (docs/adr/0028). Each step is one batch that leaves every row in one form
 * or the other, both of which can be read, so this can stop anywhere and be
 * run again. Each row's plain form is set aside in `plain_rows` first;
 * clearing those is a step of its own (`clearCopies`), which nothing here
 * takes. Says counts, never contents. Server only.
 */

import {
  and,
  eq,
  getTableColumns,
  getTableName,
  gte,
  inArray,
  lt,
  or,
  sql,
} from 'drizzle-orm'
import { sealer, setState, stateOf } from './keys'
import { SEALED_TABLES, SHARED, isShared } from './tables'
import type { SQL } from 'drizzle-orm'
import type { SQLiteColumn, SQLiteTable } from 'drizzle-orm/sqlite-core'
import type { BatchItem } from 'drizzle-orm/batch'
import type { SealedTable } from './tables'
import type { Sealer } from './sealer'
import type { Database } from '@/lib/db'
import {
  alertMarks,
  fantasyMoves,
  kalshiPrices,
  lineupChanges,
  plainRows,
} from '@/lib/db/schema'

/** Rows a batch: each is two statements, and a league's can be large. */
const BATCH = 50
/** Markets a batch: each one's price history moves whole. */
const MARKETS = 20

type Row = Record<string, unknown>
type Columns = Record<string, SQLiteColumn>
type Way = 'seal' | 'open'

const columnsOf = (table: SQLiteTable) =>
  getTableColumns(table) as unknown as Columns

/** The rows with a parent whose id changes as they're sealed. */
const PARENTS = new Map<string, string>([
  ['predictions', 'predictionId'],
  ['fantasy_leagues', 'leagueRowId'],
])

/** This person's rows of a table. */
function theirs(table: SQLiteTable, spec: SealedTable, owner: string) {
  const c = columnsOf(table)
  if (isShared(spec)) return undefined
  if (spec.owner) return eq(c[spec.owner], owner)
  const [id] = Object.keys(spec.ids!)
  // A range, so the id's index is used: `~` is followed by `\x7f`.
  return and(sql`${c[id]} >= ${`${owner}~`}`, sql`${c[id]} < ${`${owner}\x7f`}`)
}

/** Every column holding something sealed, and how it then begins. */
const sealedColumns = (spec: SealedTable): Array<[string, RegExp, string]> => [
  ...Object.keys(spec.matches ?? {}).map((c): [string, RegExp, string] => [
    c,
    /^m1\./,
    'm1.',
  ]),
  ...[...(spec.seals ?? []), ...(spec.box ? [spec.box.into] : [])].map(
    (c): [string, RegExp, string] => [c, /^s1\./, 's1.'],
  ),
  // A table with nothing else sealed: its ids, whose match comes after whose.
  ...(spec.matches || spec.seals || spec.box ? [] : Object.keys(spec.ids!)).map(
    (c): [string, RegExp, string] => [c, /~m1\./, 'm1.'],
  ),
]

/** Rows with anything still in the form it's being moved from. */
function unmoved(table: SQLiteTable, spec: SealedTable, way: Way): SQL {
  const c = columnsOf(table)
  return or(
    ...sealedColumns(spec).map(([name, , start]) => {
      // JSON columns keep it in quotes.
      const sealed = spec.ids?.[name]
        ? sql`instr(${c[name]}, ${`~${start}`}) > 0`
        : sql`ltrim(substr(${c[name]}, 1, 4), '"') like ${`${start}%`}`
      return way === 'seal'
        ? sql`(${c[name]} is not null and not ${sealed})`
        : sealed
    }),
  )!
}

const primaryOf = (table: SQLiteTable, spec: SealedTable, row: Row): SQL =>
  and(
    ...spec.key.map((k) => sql`${columnsOf(table)[k]} = ${row[k] as string}`),
  )!

/** Is there no row yet under the key this one is going to? */
const free = (table: SQLiteTable, spec: SealedTable, to: Row): SQL =>
  sql`not exists (select 1 from ${table} as "there" where ${sql.join(
    spec.key.map((k) => {
      const c = columnsOf(table)[k]
      return sql`"there".${sql.identifier(c.name)} = ${k in to ? to[k] : c}`
    }),
    sql` and `,
  )})`

async function batch(db: Database, queries: Array<BatchItem<'sqlite'>>) {
  if (queries.length > 0)
    await db.batch(
      queries as [BatchItem<'sqlite'>, ...Array<BatchItem<'sqlite'>>],
    )
}

/**
 * One row's move. A row whose id changes is put back under its new one, its
 * children moved to it, and the old one dropped, so no child is ever
 * without its parent.
 */
function moveRow(
  db: Database,
  [table, spec]: [SQLiteTable, SealedTable],
  row: Row,
  to: Row,
  owner: string,
  { copy, late, since }: { copy: boolean; late: boolean; since: string },
): Array<BatchItem<'sqlite'>> {
  const name = getTableName(table)
  const out: Array<BatchItem<'sqlite'>> = []
  const at = new Date().toISOString()
  const where = primaryOf(table, spec, row)
  if (copy)
    out.push(
      db
        .insert(plainRows)
        .values({
          table: name,
          rowKey: spec.key.map((k) => String(row[k])).join('|'),
          viewerId: owner === SHARED ? null : owner,
          row,
          savedAt: at,
        })
        // One from a move since undone is out of date.
        .onConflictDoUpdate({
          target: [plainRows.table, plainRows.rowKey],
          set: { row, savedAt: at },
          setWhere: lt(plainRows.savedAt, since),
        }),
    )
  const childKey = PARENTS.get(name)
  if (!childKey || row.id === to.id) {
    // A row already there in the form it's going to was written since.
    out.push(
      db
        .update(table)
        .set(to)
        .where(
          and(
            where,
            spec.key.every((k) => row[k] === to[k])
              ? undefined
              : free(table, spec, to),
          ),
        ),
    )
    if (!spec.key.every((k) => row[k] === to[k]))
      out.push(db.delete(table).where(where))
    return out
  }
  // One made afresh since (a league found again, a Prediction synced) has
  // none of what was chosen or first seen: this one's stands. Unless this is
  // the one made afresh, by a request that began before the move.
  const put = db.insert(table).values(to)
  out.push(
    late
      ? put.onConflictDoNothing()
      : put.onConflictDoUpdate({ target: columnsOf(table).id, set: to }),
  )
  for (const [child, c] of SEALED_TABLES)
    if (c.ids?.[childKey] && child !== table) {
      // Kept without a foreign key: moved with its own rows instead.
      if (childKey === 'predictionId' && c.owner) continue
      const fk = columnsOf(child)[childKey]
      out.push(
        db
          .update(child)
          .set({ [childKey]: to.id })
          .where(
            and(
              sql`${fk} = ${row.id as string}`,
              c.key.includes(childKey)
                ? free(child, c, { [childKey]: to.id })
                : undefined,
            ),
          ),
        // What's left is there already.
        db.delete(child).where(sql`${fk} = ${row.id as string}`),
      )
    }
  out.push(db.delete(table).where(where))
  return out
}

/** Which of these have already been moved, in the move begun at `since`. */
async function movedAlready(
  db: Database,
  table: SQLiteTable,
  rows: Array<Row>,
  since: string,
): Promise<Set<string>> {
  const name = getTableName(table)
  if (!PARENTS.has(name)) return new Set()
  const copies = await db
    .select({ id: plainRows.rowKey })
    .from(plainRows)
    .where(
      and(
        eq(plainRows.table, name),
        inArray(
          plainRows.rowKey,
          rows.map((row) => String(row.id)),
        ),
        gte(plainRows.savedAt, since),
      ),
    )
  return new Set(copies.map((c) => c.id))
}

/** Every one of a person's rows in one table. Returns how many. */
async function moveTable(
  db: Database,
  s: Sealer,
  entry: [SQLiteTable, SealedTable],
  owner: string,
  way: Way,
  copies: boolean,
  until = Infinity,
): Promise<number> {
  const [table, spec] = entry
  const copy = copies && way === 'seal'
  // When this move began. Once it's done, every copy is from it.
  const held = await stateOf(db, owner)
  const since = held?.state === 'moving' ? held.since : ''
  let moved = 0
  for (;;) {
    const rows: Array<Row> = await db
      .select()
      .from(table)
      .where(and(theirs(table, spec, owner), unmoved(table, spec, way)))
      .limit(BATCH)
    if (rows.length === 0 || Date.now() > until) return moved
    const before = copy
      ? await movedAlready(db, table, rows, since)
      : new Set<string>()
    const queries = rows.flatMap((row) => {
      for (const c of Object.keys(spec.ids ?? {}))
        if (!String(row[c]).startsWith(`${owner}~`))
          throw new Error(`${getTableName(table)}: an id doesn’t say whose`)
      // Its parent may have moved first: whatever form its id is in.
      const plain = s.open(table, row)
      const to =
        way === 'open' ? plain : (s.row(table, plain) as unknown as Row)
      if (way === 'seal' && !same(s.open(table, to), plain))
        throw new Error(`${getTableName(table)}: wouldn’t open again`)
      return moveRow(db, entry, row, to, owner, {
        copy,
        late: before.has(String(row.id)),
        since,
      })
    })
    await batch(db, queries)
    moved += rows.length
  }
}

const same = (a: unknown, b: unknown): boolean =>
  JSON.stringify(a) === JSON.stringify(b)

/**
 * Is a lineup change or roster move of theirs on its way to ESPN? A league
 * sends one at a time, told by its id, which is about to change.
 */
async function sending(db: Database, owner: string): Promise<boolean> {
  const found = await Promise.all([
    db
      .select({ id: lineupChanges.id })
      .from(lineupChanges)
      .where(
        and(
          eq(lineupChanges.viewerId, owner),
          eq(lineupChanges.status, 'sending'),
        ),
      )
      .limit(1)
      .get(),
    db
      .select({ id: fantasyMoves.id })
      .from(fantasyMoves)
      .where(
        and(
          eq(fantasyMoves.viewerId, owner),
          eq(fantasyMoves.status, 'sending'),
        ),
      )
      .limit(1)
      .get(),
  ])
  return found.some(Boolean)
}

/** Which Alerts were sent: their keys name Predictions. */
async function moveMarks(
  db: Database,
  s: Sealer,
  owner: string,
  way: Way,
): Promise<number> {
  const rows = await db
    .select()
    .from(alertMarks)
    .where(sql`instr(${alertMarks.key}, ${`:${owner}~`}) > 0`)
  const due = rows.flatMap((m) => {
    const to = way === 'seal' ? s.mark(s.openMark(m.key)) : s.openMark(m.key)
    return to === m.key ? [] : [{ from: m.key, to, at: m.at }]
  })
  for (let i = 0; i < due.length; i += BATCH)
    await batch(
      db,
      due
        .slice(i, i + BATCH)
        .flatMap((m) => [
          db
            .insert(alertMarks)
            .values({ key: m.to, at: m.at })
            .onConflictDoNothing(),
          db.delete(alertMarks).where(eq(alertMarks.key, m.from)),
        ]),
    )
  return due.length
}

/** Price history, by market: a market's points all change together. */
async function movePrices(
  db: Database,
  s: Sealer,
  way: Way,
  until = Infinity,
): Promise<number> {
  const rows = await db
    .selectDistinct({ ticker: kalshiPrices.ticker })
    .from(kalshiPrices)
    .where(
      way === 'seal'
        ? sql`substr(${kalshiPrices.ticker}, 1, 3) <> 'm1.'`
        : sql`substr(${kalshiPrices.ticker}, 1, 3) = 'm1.'`,
    )
  const moves = rows.map((row) => {
    const to =
      way === 'seal' ? s.row(kalshiPrices, row) : s.open(kalshiPrices, row)
    const from = eq(kalshiPrices.ticker, row.ticker)
    return [
      // A minute already there in the form it's going to was written since.
      db
        .delete(kalshiPrices)
        .where(
          and(
            from,
            sql`exists (select 1 from ${kalshiPrices} as "there" where "there".ticker = ${to.ticker} and "there".at = ${kalshiPrices.at})`,
          ),
        ),
      db.update(kalshiPrices).set({ ticker: to.ticker }).where(from),
    ]
  })
  let moved = 0
  for (; moved < moves.length && Date.now() <= until; moved += MARKETS)
    await batch(db, moves.slice(moved, moved + MARKETS).flat())
  return Math.min(moved, moves.length)
}

const tablesOf = (owner: string) =>
  SEALED_TABLES.filter(([, spec]) => isShared(spec) === (owner === SHARED))

/**
 * Begin, or take up, a move: true once `settleMs` have gone by since it
 * began. Until then something already running may still write the old form,
 * so a pass is made again before the move is called done.
 */
async function begin(
  db: Database,
  owner: string,
  state: 'moving' | 'opening',
  settleMs: number,
): Promise<boolean> {
  const now = await stateOf(db, owner)
  if (now?.state === (state === 'moving' ? 'sealed' : 'plain')) return true
  if (now?.state !== state) await setState(db, owner, state)
  const since = now?.state === state ? Date.parse(now.since) : Date.now()
  return Date.now() - since >= settleMs
}

interface MoveOptions {
  copies?: boolean
  /** Long enough for whatever was running when it began to have finished. */
  settleMs?: number
  /** Stop after this long, and take it up again on the next pass. */
  budgetMs?: number
}

/**
 * Seal everything a person has (or, for `*`, the shared markets), setting
 * each row's plain form aside. Returns rows moved, by table.
 */
export async function sealAll(
  db: Database,
  owner: string,
  { copies = true, settleMs = 0, budgetMs = Infinity }: MoveOptions = {},
): Promise<Record<string, number>> {
  const counts: Record<string, number> = {}
  const was = (await stateOf(db, owner))?.state
  if (was !== 'sealed' && was !== 'moving' && (await sending(db, owner)))
    return counts
  const settled = await begin(db, owner, 'moving', settleMs)
  const s = await sealer(db, owner)
  const until = Date.now() + budgetMs
  // Rows with children first: they move with them.
  for (const entry of tablesOf(owner)) {
    const name = getTableName(entry[0])
    counts[name] =
      entry[0] === kalshiPrices
        ? await movePrices(db, s, 'seal', until)
        : await moveTable(db, s, entry, owner, 'seal', copies, until)
  }
  if (owner !== SHARED)
    counts.alert_marks = await moveMarks(db, s, owner, 'seal')
  if (Date.now() > until) return counts
  const left = await check(db, owner)
  if (left.plain > 0 || left.unopened > 0)
    throw new Error(
      `Not all sealed: ${left.plain} plain, ${left.unopened} won’t open`,
    )
  if (settled && was !== 'sealed') await setState(db, owner, 'sealed')
  return counts
}

/** Take a person's rows back out: plain again, as older code reads them. */
export async function openAll(
  db: Database,
  owner: string,
  { settleMs = 0, budgetMs = Infinity }: Omit<MoveOptions, 'copies'> = {},
): Promise<Record<string, number>> {
  const counts: Record<string, number> = {}
  if ((await stateOf(db, owner)) === null) return counts
  const settled = await begin(db, owner, 'opening', settleMs)
  const until = Date.now() + budgetMs
  const s = await sealer(db, owner)
  for (const entry of tablesOf(owner))
    counts[getTableName(entry[0])] =
      entry[0] === kalshiPrices
        ? await movePrices(db, s, 'open', until)
        : await moveTable(db, s, entry, owner, 'open', false, until)
  if (owner !== SHARED)
    counts.alert_marks = await moveMarks(db, s, owner, 'open')
  if (settled && Date.now() <= until) await setState(db, owner, 'plain')
  return counts
}

export interface Checked {
  rows: number
  /** Not sealed. */
  plain: number
  /** Sealed, and wouldn't open. */
  unopened: number
  /** Copies whose row, opened, says the same. */
  copiesSame: number
  /** Copies whose row has changed since, or is gone. */
  copiesChanged: number
}

/** Read every one of a person's rows, and hold them against their copies. */
export async function check(db: Database, owner: string): Promise<Checked> {
  const s = await sealer(db, owner)
  const out = {
    rows: 0,
    plain: 0,
    unopened: 0,
    copiesSame: 0,
    copiesChanged: 0,
  }
  for (const [table, spec] of tablesOf(owner)) {
    const name = getTableName(table)
    if (table === kalshiPrices) {
      const plain = await db
        .select({ n: sql<number>`count(*)` })
        .from(table)
        .where(unmoved(table, spec, 'seal'))
        .get()
      out.plain += plain?.n ?? 0
      continue
    }
    const c = columnsOf(table)
    const order = spec.key.map((k) => c[k])
    const opened = new Map<string, string>()
    for (let offset = 0; ; offset += 200) {
      const rows: Array<Row> = await db
        .select()
        .from(table)
        .where(theirs(table, spec, owner))
        .orderBy(...order)
        .limit(200)
        .offset(offset)
      for (const row of rows) {
        out.rows++
        if (
          sealedColumns(spec).some(
            ([col, form]) => row[col] !== null && !form.test(String(row[col])),
          )
        )
          out.plain++
        try {
          const plain = s.open(table, row)
          opened.set(
            spec.key.map((k) => String(plain[k])).join('|'),
            JSON.stringify(plain),
          )
        } catch {
          out.unopened++
        }
      }
      if (rows.length < 200) break
    }
    for (let offset = 0; ; offset += 200) {
      const copies = await db
        .select()
        .from(plainRows)
        .where(
          and(
            eq(plainRows.table, name),
            owner === SHARED
              ? sql`${plainRows.viewerId} is null`
              : eq(plainRows.viewerId, owner),
          ),
        )
        .orderBy(plainRows.rowKey)
        .limit(200)
        .offset(offset)
      for (const copy of copies) {
        // A child's copy may name its parent's sealed id: open it first.
        const plain = s.open(table, copy.row)
        const now = opened.get(spec.key.map((k) => String(plain[k])).join('|'))
        if (now === JSON.stringify(plain)) out.copiesSame++
        else out.copiesChanged++
      }
      if (copies.length < 200) break
    }
  }
  return out
}

/**
 * Clear a person's plain copies. Its own step, with the owner's own say-so:
 * `confirm` is the count `check` gave. Time Travel keeps them 30 days more.
 */
export async function clearCopies(
  db: Database,
  owner: string,
  confirm: number,
): Promise<number> {
  const whose =
    owner === SHARED
      ? sql`${plainRows.viewerId} is null`
      : eq(plainRows.viewerId, owner)
  if ((await stateOf(db, owner))?.state !== 'sealed')
    throw new Error('Not sealed: the copies stay')
  const { plain, unopened } = await check(db, owner)
  if (plain > 0 || unopened > 0)
    throw new Error('Not all sealed and readable: the copies stay')
  const n = await db
    .select({ n: sql<number>`count(*)` })
    .from(plainRows)
    .where(whose)
    .get()
  if (n?.n !== confirm) throw new Error(`${n?.n} copies, not ${confirm}`)
  await db.delete(plainRows).where(whose)
  return confirm
}
