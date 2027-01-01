/**
 * People's rows, sealed on their way into D1 and opened on their way out
 * (docs/adr/0028). Code works on rows as it always has: it passes one it's
 * writing through `row` or `set`, one it read through `open`, and looks ids
 * up with `is` and `any`. What's sealed is ./tables; whose key, ./keys.
 *
 * A row that isn't sealed yet opens as it is, and while a person's rows are
 * being moved both forms are looked for. Someone with no key has plain rows,
 * which is everyone until the owner turns this on. Server only.
 */

import { eq, getTableName, sql } from 'drizzle-orm'
import { isMatch, isSealed } from './cipher'
import { SHARED, isShared, lookedUp, sealedTable } from './tables'
import type { SQL } from 'drizzle-orm'
import type { SQLiteColumn, SQLiteTable } from 'drizzle-orm/sqlite-core'
import type { Keys } from './cipher'
import type { MatchKind, SealedTable } from './tables'

/** `moving`: being sealed. `opening`: being taken back out. */
export type RowState = 'moving' | 'sealed' | 'opening' | 'plain'

export interface Held {
  keys: Keys
  state: RowState
}

type Row = Record<string, unknown>

/** Something sealed that can't be opened: says where, never what. */
export class SealedError extends Error {
  override name = 'SealedError'
}

/** `<viewer>~<rest>`; viewer ids have no `~`. */
function splitId(id: string): [owner: string, rest: string] {
  const at = id.indexOf('~')
  return at < 0 ? [id, ''] : [id.slice(0, at), id.slice(at + 1)]
}

/** An Alert's mark: `leg:<prediction>:<position>`, `settled:<prediction>`. */
const MARK = /^([a-z]+):([^:]+)((?::\d+)?)$/

export class Sealer {
  constructor(private readonly held: ReadonlyMap<string, Held> = new Map()) {}

  /** Is anything sealed here at all? */
  get on(): boolean {
    return this.held.size > 0
  }

  // ─── Writing ─────────────────────────────────────────────────────────────

  /** A whole row, as it's stored. */
  row<T extends object>(table: SQLiteTable, row: T): T {
    const spec = sealedTable(table)
    const keys = this.writing(this.ownerOf(spec, row as Row, table))
    return keys ? (this.sealRow(table, spec, keys, row as Row) as T) : row
  }

  rows<T extends object>(table: SQLiteTable, rows: ReadonlyArray<T>): Array<T> {
    return rows.map((r) => this.row(table, r))
  }

  /** Some of a row's columns, as they're stored. `key`: its key columns. */
  set<T extends object>(table: SQLiteTable, key: object, set: T): T {
    const spec = sealedTable(table)
    const whole = { ...key, ...set } as Row
    const keys = this.writing(this.ownerOf(spec, whole, table))
    if (!keys) return set
    const stored = this.sealRow(table, spec, keys, whole)
    const names = new Set(Object.keys(set))
    if (spec.box && Object.keys(spec.box.blank).some((c) => names.has(c)))
      for (const c of [spec.box.into, ...Object.keys(spec.box.blank)])
        names.add(c)
    return Object.fromEntries([...names].map((n) => [n, stored[n]])) as T
  }

  private sealRow(
    table: SQLiteTable,
    spec: SealedTable,
    keys: Keys,
    row: Row,
  ): Row {
    const out: Row = { ...row }
    const place = placeOf(table, spec, row)
    const owner = this.ownerOf(spec, row, table)
    for (const [c, kind] of Object.entries(spec.ids ?? {}))
      if (typeof row[c] === 'string') out[c] = sealId(keys, owner, row[c], kind)
    for (const [c, kind] of Object.entries(spec.matches ?? {}))
      if (row[c] !== null && row[c] !== undefined)
        out[c] = keys.match(String(row[c]), kind)
    for (const c of spec.seals ?? [])
      if (row[c] !== null && row[c] !== undefined)
        out[c] = keys.seal(row[c], place(c))
    if (spec.box) {
      const { into, blank } = spec.box
      const names = Object.keys(blank)
      const given = names.filter((c) => row[c] !== undefined)
      if (given.length > 0) {
        if (given.length < names.length)
          throw new Error(`${getTableName(table)}: sealed together, or not`)
        for (const c of names) out[c] = blank[c]
        out[into] = keys.seal(
          names.map((c) => row[c]),
          place(into),
        )
      }
    }
    return out
  }

  // ─── Reading ─────────────────────────────────────────────────────────────

  /**
   * A row as it was written, whichever columns were selected: they must be
   * named as in the schema, with the row's key and whose it is (`viewerId`,
   * or an id that starts with it) among them if any is sealed.
   */
  open<T extends object>(table: SQLiteTable, row: T): T {
    const spec = sealedTable(table)
    const from = row as Row
    if (!hasSealed(spec, from)) return row
    const owner = this.ownerOf(spec, from, table)
    const keys = this.reading(owner, table)
    const out: Row = { ...from }
    try {
      for (const [c, kind] of Object.entries(spec.ids ?? {}))
        if (typeof from[c] === 'string') out[c] = openId(keys, from[c], kind)
      for (const [c, kind] of Object.entries(spec.matches ?? {}))
        if (isMatch(from[c])) {
          const value = keys.openMatch(from[c], kind)
          // Fantasy's own Player ids are numbers.
          out[c] = c === 'espnId' ? Number(value) : value
        }
      const place = placeOf(table, spec, out)
      if (spec.box && isSealed(from[spec.box.into])) {
        const values = keys.open(
          from[spec.box.into] as string,
          place(spec.box.into),
        ) as Array<unknown>
        Object.keys(spec.box.blank).forEach((c, i) => {
          if (c in from) out[c] = values[i]
        })
      } else
        for (const c of spec.seals ?? [])
          if (isSealed(from[c])) out[c] = keys.open(from[c], place(c))
    } catch {
      throw new SealedError(`Couldn’t open a row of ${getTableName(table)}`)
    }
    return out as T
  }

  opened<T extends object>(
    table: SQLiteTable,
    rows: ReadonlyArray<T>,
  ): Array<T> {
    return rows.map((r) => this.open(table, r))
  }

  /** `open`, for a row that may not be there. */
  maybe<T extends object>(table: SQLiteTable, row: T | undefined) {
    return row && this.open(table, row)
  }

  // ─── Looking up ──────────────────────────────────────────────────────────

  /** `column = value`. `owner`: whose rows, for an id that doesn't say. */
  is(column: SQLiteColumn, value: string, owner?: string): SQL {
    const forms = this.forms(column, value, owner)
    return forms.length === 1
      ? eq(column, forms[0])
      : sql`${column} in (${sql.join(
          forms.map((f) => sql`${f}`),
          sql`, `,
        )})`
  }

  /**
   * `column in (values)`, one bound value however many. With no `owner`,
   * anybody's: each person's own form of each.
   */
  any(
    column: SQLiteColumn,
    values: ReadonlyArray<string>,
    owner?: string,
  ): SQL {
    const look = lookedUp(column)
    const owners =
      look.id || look.shared || owner !== undefined
        ? [owner]
        : [...this.held.keys()].filter((o) => o !== SHARED)
    const forms = new Set(
      owners.length === 0
        ? values
        : values.flatMap((v) =>
            owners.flatMap((o) => this.forms(column, v, o)),
          ),
    )
    // Somebody with no key yet, or a key still moving, has plain rows.
    if (!look.id && !look.shared && owner === undefined)
      for (const v of values) forms.add(v)
    return sql`${column} in (select value from json_each(${JSON.stringify([...forms])}))`
  }

  private forms(
    column: SQLiteColumn,
    value: string,
    owner?: string,
  ): Array<string> {
    if (!this.on) return [value]
    const { kind, id, shared } = lookedUp(column)
    const whose = shared ? SHARED : id ? splitId(value)[0] : owner
    if (whose === undefined)
      throw new Error(`Whose ${column.name}? Say, or use any()`)
    const h = this.held.get(whose)
    if (!h) return [value]
    const sealed = id
      ? sealId(h.keys, whose, value, kind)
      : h.keys.match(value, kind)
    return h.state === 'sealed' ? [sealed] : [sealed, value]
  }

  // ─── Alerts' marks ───────────────────────────────────────────────────────

  /** An Alert's mark as it's stored: it names a Prediction. */
  mark(key: string): string {
    const m = MARK.exec(key)
    if (!m) return key
    const [owner, rest] = splitId(m[2])
    const keys = this.writing(owner)
    return keys && rest
      ? `${m[1]}:${owner}~${keys.match(rest, 'market')}${m[3]}`
      : key
  }

  /** Every form a mark may be stored in: both, until all are sealed. */
  markForms(key: string): Array<string> {
    const m = MARK.exec(key)
    const h = m && this.held.get(splitId(m[2])[0])
    if (!h) return [key]
    const sealed = `${m[1]}:${sealId(h.keys, splitId(m[2])[0], m[2], 'market')}${m[3]}`
    return h.state === 'sealed' ? [sealed] : [sealed, key]
  }

  openMark(key: string): string {
    const m = MARK.exec(key)
    if (!m) return key
    const [owner, rest] = splitId(m[2])
    return isMatch(rest)
      ? `${m[1]}:${openId(this.reading(owner), m[2], 'market')}${m[3]}`
      : key
  }

  // ─── A value kept outside D1 (a Durable Object's storage) ────────────────

  sealValue(owner: string, place: string, value: unknown): unknown {
    const keys = this.writing(owner)
    return keys ? keys.seal(value, place) : value
  }

  openValue(owner: string, place: string, value: unknown): unknown {
    return isSealed(value) ? this.reading(owner).open(value, place) : value
  }

  // ─── Whose ───────────────────────────────────────────────────────────────

  /** Whose row it is: their column, or the start of an id of theirs. */
  private ownerOf(spec: SealedTable, row: Row, table: SQLiteTable): string {
    if (isShared(spec)) return SHARED
    if (spec.owner && typeof row[spec.owner] === 'string')
      return row[spec.owner] as string
    for (const c of Object.keys(spec.ids ?? {}))
      if (typeof row[c] === 'string') return splitId(row[c])[0]
    if (!this.on) return ''
    throw new Error(`${getTableName(table)}: select viewerId or its id too`)
  }

  private writing(owner: string): Keys | null {
    const h = this.held.get(owner)
    return h && (h.state === 'moving' || h.state === 'sealed') ? h.keys : null
  }

  private reading(owner: string, table?: SQLiteTable): Keys {
    const h = this.held.get(owner)
    if (!h)
      throw new SealedError(
        `No key here for a sealed row${table ? ` of ${getTableName(table)}` : ''}`,
      )
    return h.keys
  }
}

/** Nothing sealed, nothing to open. */
export const PLAIN = new Sealer()

/** An id that doesn't start with whose it is names nothing: left alone. */
function sealId(
  keys: Keys,
  owner: string,
  id: string,
  kind: MatchKind,
): string {
  const [whose, rest] = splitId(id)
  return whose === owner && rest && !isMatch(rest)
    ? `${owner}~${keys.match(rest, kind)}`
    : id
}

function openId(keys: Keys, id: string, kind: MatchKind): string {
  const [owner, rest] = splitId(id)
  return isMatch(rest) ? `${owner}~${keys.openMatch(rest, kind)}` : id
}

/** Where a value may be opened: its table, its column and its row. */
function placeOf(table: SQLiteTable, spec: SealedTable, row: Row) {
  const key = spec.key.map((c) => row[c])
  return (column: string): string => {
    if (key.some((k) => k === undefined))
      throw new Error(`${getTableName(table)}: select its key too`)
    return `${getTableName(table)}|${column}|${key.join('|')}`
  }
}

function hasSealed(spec: SealedTable, row: Row): boolean {
  for (const c of Object.keys(spec.ids ?? {})) {
    const v = row[c]
    if (typeof v === 'string' && isMatch(splitId(v)[1])) return true
  }
  for (const c of Object.keys(spec.matches ?? {}))
    if (isMatch(row[c])) return true
  if (spec.box && isSealed(row[spec.box.into])) return true
  return (spec.seals ?? []).some((c) => isSealed(row[c]))
}
