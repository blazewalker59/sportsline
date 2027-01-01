/**
 * A Viewer's Record entries (docs/adr/0029). Settled Predictions are kept
 * many to a row, in `record_parts`: opening a value sealed by itself costs
 * the Worker tens of microseconds, and a Record has a dozen for each
 * Prediction ever made. What's open, new or changed since is read from its
 * own row, and always stands over a part's. Server only.
 *
 * Nothing that writes Predictions has to know: triggers (drizzle/0056) take
 * a changed one out of `record_entries`, and everything when one is deleted
 * or a market's result is corrected.
 */

import { gunzipSync, gzipSync } from 'node:zlib'
import { and, asc, desc, eq, getTableColumns, lt, ne, sql } from 'drizzle-orm'
import { legStatus } from './legState'
import type { RecordEntry, RecordLeg } from './record'
import type { Sealer } from '@/lib/sealed/sealer'
import type { Database } from '@/lib/db'
import {
  kalshiMarkets,
  predictionLegs,
  predictions,
  recordEntries,
  recordParts,
} from '@/lib/db/schema'
import { sealer } from '@/lib/sealed/keys'

/** Settled ones read from their own rows before they're put in a part. */
const KEEP_AT = 20
/** Entries a part: its row stays far below D1's 2 MB. */
const PART = 400

/** `wait`: its market, until that has a result. */
type KeptLeg = RecordLeg & { wait?: [ticker: string, side: 'yes' | 'no'] }
interface Kept {
  ticker: string
  entry: Omit<RecordEntry, 'legs'>
  legs: Array<KeptLeg>
}

const pack = (kept: ReadonlyArray<Kept>): string =>
  gzipSync(JSON.stringify(kept)).toString('base64')
const unpack = (data: string): Array<Kept> =>
  JSON.parse(gunzipSync(Buffer.from(data, 'base64')).toString('utf8'))

/** In no part as they are now. */
const loose = (viewerId: string) =>
  and(
    eq(predictions.viewerId, viewerId),
    sql`not exists (select 1 from ${recordEntries} where ${recordEntries.predictionId} = ${predictions.id} and ${recordEntries.part} > 0)`,
  )

const legsWhere = (db: Database, where: ReturnType<typeof and>) =>
  db
    .select(getTableColumns(predictionLegs))
    .from(predictions)
    .innerJoin(predictionLegs, eq(predictionLegs.predictionId, predictions.id))
    .where(where)
    .orderBy(predictionLegs.predictionId, predictionLegs.position)

function keptOf(
  s: Sealer,
  rows: ReadonlyArray<typeof predictions.$inferSelect>,
  legs: ReadonlyArray<typeof predictionLegs.$inferSelect>,
): Array<Kept> {
  const legsOf = new Map<string, Array<KeptLeg>>()
  for (const l of s.opened(predictionLegs, legs)) {
    const list = legsOf.get(l.predictionId) ?? []
    list.push({
      series: l.eventTicker.split('-')[0],
      playerProp: l.playerId !== null,
      status: 'pending',
      wait: [l.marketTicker, l.side],
    })
    legsOf.set(l.predictionId, list)
  }
  return s.opened(predictions, rows).map((r) => ({
    ticker: r.marketTicker,
    entry: {
      id: r.id,
      kind: r.kind,
      title: r.title,
      cost: r.cost,
      status: r.status,
      result: r.result,
      pnl: r.pnl,
      ...(r.sold && { sold: r.sold }),
      madeAt: r.tradedAt ?? r.openedAt,
      settledAt: r.settledAt,
      entryChance: r.contracts > 0 ? r.cost / r.contracts : null,
    },
    legs: legsOf.get(r.id) ?? [],
  }))
}

/** How each Leg still waiting came out, where its market now has a result. */
async function settleLegs(
  db: Database,
  s: Sealer,
  kept: ReadonlyArray<Kept>,
): Promise<void> {
  const waiting = kept.flatMap((k) => k.legs.filter((l) => l.wait))
  const tickers = [...new Set(waiting.map((l) => l.wait![0]))]
  if (tickers.length === 0) return
  const results = new Map(
    (
      await db
        .select({ ticker: kalshiMarkets.ticker, result: kalshiMarkets.result })
        .from(kalshiMarkets)
        .where(s.any(kalshiMarkets.ticker, tickers))
    ).map((row) => {
      const m = s.open(kalshiMarkets, row)
      return [m.ticker, m.result]
    }),
  )
  for (const l of waiting) {
    const [ticker, side] = l.wait!
    const result = results.get(ticker)
    if (result !== 'yes' && result !== 'no' && result !== 'scalar') continue
    l.status = legStatus(side, result).status
    delete l.wait
  }
}

/** Every Prediction the Viewer has made, as the Record has it. */
export async function readEntries(
  db: Database,
  viewerId: string,
): Promise<Array<RecordEntry>> {
  const s = await sealer(db, viewerId)
  // One transaction: nothing moves into a part between these.
  const [rows, legs, parts] = await db.batch([
    db.select().from(predictions).where(loose(viewerId)),
    legsWhere(db, loose(viewerId)),
    db
      .select()
      .from(recordParts)
      .where(eq(recordParts.viewerId, viewerId))
      .orderBy(asc(recordParts.part)),
  ])
  // The latest stands: a later part over an earlier, its own row over both.
  const by = new Map<string, Kept>()
  for (const p of s.opened(recordParts, parts))
    for (const k of unpack(p.data)) by.set(k.entry.id, k)
  for (const k of keptOf(s, rows, legs)) by.set(k.entry.id, k)
  const all = [...by.values()]
  await settleLegs(db, s, all)
  // By market: the order the table's index gave while its tickers were plain,
  // so entries made at the same moment stay as they were.
  all.sort((a, b) => (a.ticker < b.ticker ? -1 : a.ticker > b.ticker ? 1 : 0))
  return all.map(({ entry, legs: theirs }) => ({
    ...entry,
    legs: theirs.map(({ wait: _, ...leg }) => leg),
  }))
}

/**
 * Put settled Predictions that are in no part into one, once there are a
 * few. Returns how many. Any of them changing meanwhile, or another of
 * these running, and nothing is kept: the next sync does it.
 */
export async function keepEntries(
  db: Database,
  viewerId: string,
): Promise<number> {
  const over = and(loose(viewerId), ne(predictions.status, 'open'))
  const due = await db
    .select({ id: predictions.id })
    .from(predictions)
    .where(over)
    .orderBy(predictions.settledAt)
    .limit(PART)
  if (due.length < KEEP_AT) return 0
  const s = await sealer(db, viewerId)
  // Ours to put away, for as long as the triggers leave them marked so.
  const claim = -1 - Math.floor(Math.random() * 2 ** 48)
  const claimed = eq(recordEntries.part, claim)
  const ids = JSON.stringify(due.map((d) => d.id))
  const ours = sql`${predictions.id} in (select ${recordEntries.predictionId} from ${recordEntries} where ${and(eq(recordEntries.viewerId, viewerId), claimed)})`
  const [, rows, legs, last] = await db.batch([
    db
      .insert(recordEntries)
      .select(
        db
          .select({
            predictionId: predictions.id,
            viewerId: predictions.viewerId,
            part: sql<number>`${claim}`.as('part'),
          })
          .from(predictions)
          .where(
            and(
              over,
              sql`${predictions.id} in (select value from json_each(${ids}))`,
            ),
          ),
      )
      .onConflictDoUpdate({
        target: recordEntries.predictionId,
        set: { part: claim },
        setWhere: lt(recordEntries.part, 0),
      }),
    db.select().from(predictions).where(ours),
    legsWhere(db, and(ours)),
    db
      .select()
      .from(recordParts)
      .where(eq(recordParts.viewerId, viewerId))
      .orderBy(desc(recordParts.part))
      .limit(1),
  ])
  if (rows.length === 0) return 0
  const made = keptOf(s, rows, legs)
  const before = last.at(0)
  const into = before && before.count + made.length <= PART ? before : null
  const now = new Set(made.map((k) => k.entry.id))
  const kept = [
    ...(into
      ? unpack(s.open(recordParts, into).data).filter(
          (k) => !now.has(k.entry.id),
        )
      : []),
    ...made,
  ]
  await settleLegs(db, s, kept)
  const row = {
    viewerId,
    part: into?.part ?? (before?.part ?? 0) + 1,
    rev: crypto.randomUUID(),
    count: kept.length,
  }
  const { data } = s.row(recordParts, { ...row, data: pack(kept) })
  const allOurs = sql`(select count(*) from ${recordEntries} where ${and(eq(recordEntries.viewerId, viewerId), claimed)}) = ${rows.length}`
  const there = and(
    eq(recordParts.viewerId, viewerId),
    eq(recordParts.part, row.part),
  )
  await db.batch([
    into
      ? db
          .update(recordParts)
          .set({ rev: row.rev, count: row.count, data })
          .where(and(there, eq(recordParts.rev, into.rev), allOurs))
      : db
          .insert(recordParts)
          .select(
            sql`select ${viewerId}, ${row.part}, ${row.rev}, ${row.count}, ${data} where ${allOurs}`,
          )
          .onConflictDoNothing(),
    db
      .update(recordEntries)
      .set({ part: row.part })
      .where(
        and(
          eq(recordEntries.viewerId, viewerId),
          claimed,
          sql`exists (select 1 from ${recordParts} where ${and(there, eq(recordParts.rev, row.rev))})`,
        ),
      ),
  ])
  return rows.length
}
