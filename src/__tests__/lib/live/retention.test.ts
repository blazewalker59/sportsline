import { describe, expect, it } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import {
  DELETE_ITEMS,
  RETENTION_DAYS,
  pruneTimelineChanges,
  retentionCutoff,
} from '@/lib/live/retention'

describe('retention', () => {
  it('keeps 30 Sports Days of Routine Plays', () => {
    expect(RETENTION_DAYS).toBe(30)
    // 2 Oct, 3pm ET is the 2 Oct Sports Day: plays before 2 Sept are trimmed.
    expect(retentionCutoff(new Date('2026-10-02T19:00:00Z'))).toBe('2026-09-02')
  })

  it('only ever deletes Routine Plays nobody reacted to', () => {
    expect(DELETE_ITEMS).toContain("kind = 'play'")
    expect(DELETE_ITEMS).toContain("significance = 'routine'")
    expect(DELETE_ITEMS).toContain('from reactions')
  })
})

type Sqlite = Awaited<ReturnType<typeof sqliteDb>>['sqlite']

/** Bun's SQLite as the slice of D1 that pruneTimelineChanges uses. */
function d1(sqlite: Sqlite, statements: Array<string>) {
  const db = sqlite as unknown as {
    query: (s: string) => {
      run: (...a: Array<unknown>) => { changes: number }
      all: (...a: Array<unknown>) => Array<Record<string, unknown>>
    }
  }
  return {
    db,
    DB: {
      prepare: (sql: string) => ({
        bind: (...args: Array<unknown>) => ({
          run: () => {
            statements.push(sql)
            const plan = db
              .query(`explain query plan ${sql}`)
              .all(...args)
              .map((r) => String(r.detail))
            statements.push(...plan)
            return Promise.resolve({
              meta: { changes: db.query(sql).run(...args).changes },
            })
          },
        }),
      }),
    },
  }
}

describe.skipIf(!isBun)('the change log', () => {
  const NOW = new Date('2026-10-10T12:00:00Z')

  /** `n` change rows, `hoursAgo` before NOW. */
  function log(sqlite: Sqlite, n: number, hoursAgo: number) {
    const at = new Date(NOW.getTime() - hoursAgo * 3_600_000).toISOString()
    sqlite.run(`WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ${n})
      INSERT INTO timeline_changes (kind, target_id, game_id, sports_day, changed_at)
      SELECT 'upsert', 'it_' || i, 'gm_1', '2026-10-08', '${at}' FROM n`)
  }

  const count = (db: ReturnType<typeof d1>['db']) =>
    Number(db.query('select count(*) c from timeline_changes').all()[0]!.c)

  it('drops only what is past 48 hours, through the changed_at index', async () => {
    const { sqlite } = await sqliteDb()
    log(sqlite, 2_500, 49)
    log(sqlite, 30, 47)
    const statements: Array<string> = []
    const env = d1(sqlite, statements)
    expect(await pruneTimelineChanges(env as never, NOW)).toBe(2_500)
    expect(count(env.db)).toBe(30)
    // Batches of 1,000: three deletes, the last short.
    expect(
      statements.filter((s) => s.startsWith('delete from timeline_changes')),
    ).toHaveLength(3)
    expect(statements.join('\n')).toContain('timeline_changes_changed_at_idx')
    // Nothing more to do.
    expect(await pruneTimelineChanges(env as never, NOW)).toBe(0)
  })

  it('stops after a bounded number of batches; the next run takes the rest', async () => {
    const { sqlite } = await sqliteDb()
    log(sqlite, 50_500, 72)
    const env = d1(sqlite, [])
    expect(await pruneTimelineChanges(env as never, NOW)).toBe(50_000)
    expect(count(env.db)).toBe(500)
    expect(await pruneTimelineChanges(env as never, NOW)).toBe(500)
    expect(count(env.db)).toBe(0)
  })
})
