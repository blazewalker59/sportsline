/**
 * Paging the Timeline, a Player's Plays and the Viewer's Reactions to the
 * end gives every item once, in order, however many share a time: Sources
 * stamp several Plays alike, and two Games' Plays can tie on their order in
 * the Game too. Real queries on the real migrations. Bun only.
 */

import { sql } from 'drizzle-orm'
import { SQLiteSyncDialect } from 'drizzle-orm/sqlite-core'
import { beforeAll, describe, expect, it } from 'vitest'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type { PageOrder } from '@/lib/db/pageCursor'
import {
  ITEM_ORDER,
  REACTION_ORDER,
  afterCursor,
  cursorAfter,
  newestFirst,
} from '@/lib/db/pageCursor'
import { readPlayerPage } from '@/lib/players/read'
import { readMyReactions } from '@/lib/reactions/read'
import { readTimeline } from '@/lib/timeline/read'

const DAY = '2026-10-17'
const ITEMS = 460

type Page = { ids: Array<string>; nextBefore: string | null }

describe.skipIf(!isBun)('paging through items that share a time', () => {
  let made: Awaited<ReturnType<typeof sqliteDb>>
  let reader: Parameters<typeof readTimeline>[0]
  /** Every item id, as the pages should give them. */
  let expected: Array<string>

  beforeAll(async () => {
    made = await sqliteDb()
    const { sqlite, db } = made
    reader = {
      db: db as never,
      viewer: { id: 'u1', name: 'V', email: 'v@example.com', image: null },
    }
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO teams (id,league,name,abbreviation) VALUES ('tm_a','nfl','A','A'),('tm_b','nfl','B','B')",
    )
    sqlite.run("INSERT INTO players (id,league,name) VALUES ('pl_1','nfl','P')")
    for (const id of ['gm_1', 'gm_2'])
      sqlite.run(
        `INSERT INTO games (id,league,sports_day,starts_at,status,away_team_id,home_team_id,away_score,home_score,updated_at) VALUES ('${id}','nfl','${DAY}','${DAY}T17:00:00Z','live','tm_a','tm_b',0,0,'${DAY}T17:00:00Z')`,
      )
    const rows = Array.from({ length: ITEMS }, (_, i) => {
      // Seven to a time, and each sequence in both Games at once.
      const at = new Date(
        Date.parse(`${DAY}T18:00:00Z`) + Math.floor(i / 7) * 1_000,
      ).toISOString()
      const game = i % 2 ? 'gm_1' : 'gm_2'
      return { id: `${game}~play~${i}`, game, at, sequence: Math.floor(i / 2) }
    })
    for (const r of rows) {
      sqlite.run(
        `INSERT INTO timeline_items (id,game_id,item_key,league,sports_day,away_team_id,home_team_id,kind,sequence,occurred_at,segment_label,away_score,home_score,description,status,significance,players) VALUES ('${r.id}','${r.game}','${r.id}','nfl','${DAY}','tm_a','tm_b','play',${r.sequence},'${r.at}','Q1',0,0,'d','active','notable','[]')`,
      )
      sqlite.run(
        `INSERT INTO item_players (item_id,player_id) VALUES ('${r.id}','pl_1')`,
      )
      sqlite.run(
        `INSERT INTO reactions (item_id,viewer_id,emoji,created_at) VALUES ('${r.id}','u1','🔥','${r.at}')`,
      )
    }
    const down = (a: string | number, b: string | number) =>
      a < b ? 1 : a > b ? -1 : 0
    expected = rows
      .sort(
        (a, b) =>
          down(a.at, b.at) || down(a.sequence, b.sequence) || down(a.id, b.id),
      )
      .map((r) => r.id)
  })

  const timeline = async (before?: string): Promise<Page> => {
    const page = await readTimeline(reader, {
      sportsDay: DAY,
      scope: 'league:nfl',
      includeRoutine: true,
      before,
    })
    return { ids: page.items.map((i) => i.id), nextBefore: page.nextBefore }
  }
  const player = async (before?: string): Promise<Page> => {
    const page = await readPlayerPage(reader, { playerId: 'pl_1', before })
    return { ids: page!.items.map((i) => i.id), nextBefore: page!.nextBefore }
  }
  const reactions = async (before?: string): Promise<Page> => {
    const page = await readMyReactions(reader, { before })
    return {
      ids: page.reactions.map((r) => r.item.id),
      nextBefore: page.nextBefore,
    }
  }
  const all = async (read: (before?: string) => Promise<Page>) => {
    const ids: Array<string> = []
    let before: string | undefined
    for (let n = 0; n < 50; n++) {
      const page = await read(before)
      ids.push(...page.ids)
      if (page.nextBefore === null) return ids
      before = page.nextBefore
    }
    throw new Error('the pages never ended')
  }

  it('gives every Timeline item once, in order', async () => {
    expect(await all(timeline)).toEqual(expected)
  })

  it('gives every one of a Player’s Plays once, in order', async () => {
    expect(await all(player)).toEqual(expected)
  })

  it('gives every Reaction once', async () => {
    const ids = await all(reactions)
    expect([...ids].sort()).toEqual([...expected].sort())
  })

  it('still takes a cursor from before: a time, and only older items', async () => {
    const at = `${DAY}T18:00:10.000Z`
    const older = expected.slice(-70)
    expect((await timeline(at)).ids).toEqual(older)
    expect((await player(at)).ids).toEqual(older.slice(0, 50))
    expect(new Set((await reactions(at)).ids).size).toBe(50)
  })

  it('reads a cursor it can’t place as a time, never failing', async () => {
    for (const odd of ['nope', '~', '~~', `${DAY}T18:00:10.000Z~x~y`, '~1~a'])
      expect((await timeline(odd)).ids.length).toBeLessThanOrEqual(100)
  })

  // Rows read are what D1 bills: a page further back must still seek on the
  // index, not walk the day or the table.
  it('seeks by index for every page', () => {
    const plan = (order: PageOrder, where: string) => {
      const query = new SQLiteSyncDialect().sqlToQuery(
        sql`SELECT 1 FROM ${order.time.table} WHERE ${sql.raw(where)} AND ${afterCursor(
          order,
          cursorAfter(
            '2026-10-17T18:00:10.000Z',
            ...order.ties.map((_, i) => i + 1),
          ),
        )} ORDER BY ${sql.join(newestFirst(order), sql`, `)} LIMIT 101`,
      )
      return (
        made.sqlite
          .query(`EXPLAIN QUERY PLAN ${query.sql}`)
          .all(...(query.params as Array<never>)) as Array<{ detail: string }>
      ).map((r) => r.detail)
    }
    expect(plan(ITEM_ORDER, `sports_day = '${DAY}'`)[0]).toMatch(
      /^SEARCH timeline_items USING INDEX timeline_items_day_time_idx \(sports_day=\? AND occurred_at<\?\)/,
    )
    expect(plan(REACTION_ORDER, "viewer_id = 'u1'")[0]).toMatch(
      /^SEARCH reactions USING (COVERING )?INDEX reactions_viewer_time_idx \(viewer_id=\? AND created_at<\?\)/,
    )
  })
})
