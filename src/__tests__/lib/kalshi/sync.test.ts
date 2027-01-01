/**
 * Bringing one Viewer's Predictions in line with Kalshi. The API is a
 * stand-in; rows land in the real migrations. Bun only.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest'
import { asWritten } from '../../helpers/asWritten'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'
import type { KalshiError as KalshiErrorClass } from '@/lib/kalshi/client'
import type * as Sync from '@/lib/kalshi/sync'
import type * as KalshiClient from '@/lib/kalshi/client'

const state = vi.hoisted(() => ({
  db: null as unknown,
  account: { keyId: 'k', signer: {} } as {
    keyId: string
    signer: object
  } | null,
  positions: [] as Array<Record<string, string>>,
  settlements: [] as Array<Record<string, unknown>>,
  markets: {} as Record<string, Record<string, unknown> | null>,
  marketError: null as Error | null,
  fills: [] as Array<Record<string, string>>,
  fillsError: null as Error | null,
  reports: [] as Array<string>,
}))

vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))

vi.mock('@/lib/ops/errors', () => ({
  reportError: (_env: unknown, scope: string) => {
    state.reports.push(scope)
    return Promise.resolve()
  },
}))

vi.mock('@/lib/kalshi/account', () => ({
  loadAccount: () => Promise.resolve(state.account),
}))

vi.mock('@/lib/kalshi/client', async (original) => {
  const mod = await original<typeof KalshiClient>()
  return {
    ...mod,
    openPositions: () => Promise.resolve(state.positions),
    recentSettlements: () => Promise.resolve(state.settlements),
    markets: (_account: unknown, tickers: Array<string>) =>
      Promise.resolve(
        tickers.flatMap((ticker) => {
          const row = state.markets[ticker]
          return row ? [row] : []
        }),
      ),
    market: (_account: unknown, ticker: string) => {
      if (state.marketError) return Promise.reject(state.marketError)
      return Promise.resolve(state.markets[ticker] ?? null)
    },
    fillsIn: () => {
      if (state.fillsError) return Promise.reject(state.fillsError)
      return Promise.resolve(state.fills)
    },
    milestoneFor: () => Promise.resolve(null),
  }
})

const env = { DB: {} } as CloudflareEnv

function market(ticker: string) {
  return {
    ticker,
    event_ticker: `E-${ticker}`,
    title: ticker,
    yes_sub_title: ticker,
    status: 'active',
  }
}

/** A fill as Kalshi lists it: `side` is what it bought, at `price`. */
function fill(
  ticker: string,
  side: 'yes' | 'no',
  count: number,
  price: number,
  over: Record<string, string> = {},
) {
  return {
    ticker,
    outcome_side: side,
    count_fp: count.toFixed(2),
    yes_price_dollars: (side === 'yes' ? price : 1 - price).toFixed(4),
    no_price_dollars: (side === 'no' ? price : 1 - price).toFixed(4),
    fee_cost: '0.0000',
    created_time: '2026-10-02T00:00:00Z',
    ...over,
  }
}

describe.skipIf(!isBun)('Kalshi sync', () => {
  let sync: typeof Sync
  let KalshiError: typeof KalshiErrorClass
  let sqlite: { run: (sql: string) => void }

  beforeEach(async () => {
    vi.stubGlobal('fetch', () =>
      Promise.reject(new Error('unexpected network fetch')),
    )
    const fresh = await sqliteDb()
    sqlite = fresh.sqlite
    state.db = fresh.db
    state.account = { keyId: 'k', signer: {} }
    state.positions = []
    state.settlements = []
    state.markets = {}
    state.marketError = null
    state.fills = []
    state.fillsError = null
    state.reports = []
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u1','V','v@example.com',1,0,0)",
    )
    sqlite.run(
      "INSERT INTO kalshi_accounts (viewer_id,key_id,key_type,key_ciphertext,key_iv,scopes,status,connected_at) VALUES ('u1','k','ed25519','c','i','[]','ok','2026-10-01T00:00:00Z')",
    )
    ;({ KalshiError } = await import('@/lib/kalshi/client'))
    sync = await import('@/lib/kalshi/sync')
  })

  const predictionRows = () =>
    (
      sqlite as unknown as {
        query: (sql: string) => { all: () => Array<Record<string, unknown>> }
      }
    )
      .query(
        'SELECT market_ticker, status, side, contracts, result, payout, traded_at FROM predictions ORDER BY market_ticker',
      )
      .all()

  const account = () =>
    (
      sqlite as unknown as {
        query: (sql: string) => {
          get: () => { status: string; last_error: string | null }
        }
      }
    )
      .query('SELECT status, last_error FROM kalshi_accounts')
      .get()

  it('does nothing without a connected account', async () => {
    state.account = null
    expect(await sync.syncAccount(env, 'u1')).toEqual({ open: 0, settled: 0 })
    await asWritten(state.db)
  })

  it('saves every Leg of a Combo too big for one D1 insert', async () => {
    const legs = Array.from({ length: 15 }, (_, i) => ({
      event_ticker: `E-L${i}`,
      market_ticker: `L${i}`,
      side: 'yes',
    }))
    for (const l of legs)
      state.markets[l.market_ticker] = market(l.market_ticker)
    state.markets.COMBO = { ...market('COMBO'), mve_selected_legs: legs }
    state.positions = [
      {
        ticker: 'COMBO',
        position_fp: '10000.00',
        market_exposure_dollars: '25',
      },
    ]

    await sync.syncAccount(env, 'u1')
    await asWritten(state.db)

    expect(state.reports).toEqual([])
    const count = (
      sqlite as unknown as {
        query: (sql: string) => { get: () => { n: number } }
      }
    )
      .query(
        "SELECT count(*) AS n FROM prediction_legs WHERE prediction_id = 'u1~COMBO'",
      )
      .get()
    expect(count.n).toBe(15)
  })

  it('saves open positions, settles new markets, closes what was sold, and dates them', async () => {
    sqlite.run(
      "INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('u1~SOLD','u1','SOLD','single','yes','Sold',1,1,'open','2026-10-01T00:00:00Z','2026-10-01T00:00:00Z'),('u1~KNOWN','u1','KNOWN','single','yes','Known',1,1,'settled','2026-10-01T00:00:00Z','2026-10-01T00:00:00Z'),('u1~GAP','u1','GAP','single','yes','Gap',4,2,'settled','2026-10-01T00:00:00Z','2026-10-01T00:00:00Z')",
    )
    sqlite.run(
      "UPDATE predictions SET result = 'won', payout = NULL, pnl = NULL WHERE market_ticker = 'GAP'",
    )
    state.positions = [
      { ticker: 'OPEN', position_fp: '10.00', market_exposure_dollars: '4.50' },
      { ticker: 'FLAT', position_fp: '0' },
      { ticker: 'NO', position_fp: '-3.00', market_exposure_dollars: '1.20' },
    ]
    const settledAt = new Date().toISOString()
    state.settlements = [
      {
        ticker: 'KNOWN',
        market_result: 'yes',
        yes_count_fp: '1',
        no_count_fp: '0',
        yes_total_cost_dollars: '1',
        no_total_cost_dollars: '0',
        revenue: 100,
        fee_cost: '0',
        settled_time: settledAt,
      },
      {
        ticker: 'WON',
        market_result: 'yes',
        yes_count_fp: '5.00',
        no_count_fp: '0',
        yes_total_cost_dollars: '2.00',
        no_total_cost_dollars: '0',
        revenue: 500,
        fee_cost: '0.10',
        settled_time: settledAt,
      },
      {
        ticker: 'LOST',
        market_result: 'no',
        yes_count_fp: '2.00',
        no_count_fp: '0',
        yes_total_cost_dollars: '1.00',
        no_total_cost_dollars: '0',
        revenue: 0,
        fee_cost: '0',
        settled_time: settledAt,
      },
      {
        ticker: 'VOID',
        market_result: 'scalar',
        yes_count_fp: '1',
        no_count_fp: '0',
        yes_total_cost_dollars: '0.5',
        no_total_cost_dollars: '0',
        revenue: 100,
        fee_cost: '0',
        settled_time: settledAt,
      },
    ]
    for (const ticker of ['OPEN', 'NO', 'WON', 'LOST', 'VOID'])
      state.markets[ticker] = market(ticker)
    state.fills = [
      fill('OPEN', 'yes', 10, 0.45, {
        created_time: '2026-10-02T00:00:00.000Z',
      }),
    ]
    const result = await sync.syncAccount(env, 'u1')
    await asWritten(state.db)
    expect(result).toEqual({ open: 2, settled: 3 })
    const rows = predictionRows()
    expect(rows.find((row) => row.market_ticker === 'OPEN')).toMatchObject({
      status: 'open',
      side: 'yes',
      contracts: 10,
      traded_at: '2026-10-02T00:00:00.000Z',
    })
    expect(rows.find((row) => row.market_ticker === 'NO')).toMatchObject({
      side: 'no',
      contracts: 3,
    })
    expect(rows.find((row) => row.market_ticker === 'SOLD')).toMatchObject({
      status: 'closed',
    })
    expect(rows.find((row) => row.market_ticker === 'WON')).toMatchObject({
      status: 'settled',
      result: 'won',
      payout: 5,
    })
    expect(rows.find((row) => row.market_ticker === 'LOST')).toMatchObject({
      result: 'lost',
    })
    expect(rows.find((row) => row.market_ticker === 'VOID')).toMatchObject({
      result: 'void',
    })
    expect(rows.find((row) => row.market_ticker === 'KNOWN')?.status).toBe(
      'settled',
    )
    const gap = rows.find((row) => row.market_ticker === 'GAP')
    expect(gap?.payout).toBe(4)
    expect(account().status).toBe('ok')
    expect(account().last_error).toBeNull()
  })

  it('records a Combo whose Leg settled in between at what it paid', async () => {
    sqlite.run(
      "INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('u1~C','u1','C','combo','yes','C',10,2.4,'open','x','x')",
    )
    const settlement = (ticker: string, over = {}) => ({
      ticker,
      market_result: 'scalar',
      yes_count_fp: '10.00',
      no_count_fp: '0',
      yes_total_cost_dollars: '2.40',
      no_total_cost_dollars: '0',
      revenue: 0,
      fee_cost: '0.10',
      settled_time: new Date().toISOString(),
      ...over,
    })
    const row = (ticker: string) =>
      predictionRows().find((r) => r.market_ticker === ticker)
    state.settlements = [
      settlement('C'),
      settlement('L', { market_result: '' }),
    ]
    state.markets.C = { ...market('C'), result: 'scalar' }
    state.markets.L = {
      ...market('L'),
      result: 'no',
      settlement_value_dollars: '0.0000',
    }
    // Kalshi hasn't said what it paid: still open, not closed or at zero.
    await sync.syncAccount(env, 'u1')
    await asWritten(state.db)
    expect(row('C')).toMatchObject({ status: 'open', result: null })
    expect(row('L')).toMatchObject({
      status: 'settled',
      result: 'lost',
      payout: 0,
    })
    state.markets.C.settlement_value_dollars = '0.7100'
    await sync.syncAccount(env, 'u1')
    await asWritten(state.db)
    expect(row('C')).toMatchObject({
      status: 'settled',
      result: 'void',
      payout: 7.1,
    })
    const pnl = (
      sqlite as unknown as {
        query: (sql: string) => { get: () => { pnl: number } }
      }
    )
      .query("SELECT pnl FROM predictions WHERE market_ticker = 'C'")
      .get().pnl
    expect(pnl).toBeCloseTo(4.6)
    expect(state.reports).toEqual([])
  })

  describe('sold before it settled', () => {
    const all = () =>
      (
        sqlite as unknown as {
          query: (sql: string) => { all: () => Array<Record<string, unknown>> }
        }
      )
        .query(
          'SELECT status, side, contracts, cost, result, payout, pnl, sold, settled_at, reconciled_at FROM predictions',
        )
        .all()
    const only = () => all()[0]
    /** As stored before sales were counted: both sides' costs as its cost. */
    const stored = (
      status: string,
      result: string | null,
      [contracts, cost, payout, pnl]: Array<number | null>,
    ) =>
      sqlite.run(
        `INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,result,payout,pnl,opened_at,traded_at,settled_at,updated_at) VALUES ('u1~S','u1','S','single','yes','S',${contracts},${cost},'${status}',${result ? `'${result}'` : 'NULL'},${payout},${pnl},'x','x',${status === 'settled' ? "'2026-10-03T00:00:00Z'" : 'NULL'},'${new Date().toISOString()}')`,
      )
    // 20 YES at 30¢, then 5 of them sold at 40¢ (5 NO at 60¢); fees 10¢.
    const part = [
      fill('S', 'yes', 20, 0.3, { fee_cost: '0.0700' }),
      fill('S', 'no', 5, 0.6, {
        fee_cost: '0.0300',
        created_time: '2026-10-02T02:00:00Z',
      }),
    ]
    // The other 15 too, at 50¢.
    const whole = [
      ...part,
      fill('S', 'no', 15, 0.5, { created_time: '2026-10-02T03:00:00Z' }),
    ]
    const settlement = (no: number, cost: number, result: string) => ({
      ticker: 'S',
      market_result: result,
      yes_count_fp: '20.00',
      yes_total_cost_dollars: '6.0000',
      no_count_fp: no.toFixed(2),
      no_total_cost_dollars: cost.toFixed(4),
      revenue: 0,
      fee_cost: '0.1000',
      settled_time: '2026-10-03T00:00:00Z',
    })

    it('counts what the sale brought when the rest loses', async () => {
      state.settlements = [settlement(5, 3, 'no')]
      state.markets.S = { ...market('S'), result: 'no' }
      state.fills = part
      await sync.syncAccount(env, 'u1')
      await asWritten(state.db)
      expect(only()).toMatchObject({
        status: 'settled',
        side: 'yes',
        result: 'lost',
        contracts: 20,
        cost: 6,
        payout: 2,
        pnl: -4.1,
        sold: 5,
      })
      expect(only().reconciled_at).not.toBeNull()
    })

    it('and when the rest wins', async () => {
      state.settlements = [settlement(5, 3, 'yes')]
      state.markets.S = { ...market('S'), result: 'yes' }
      state.fills = part
      await sync.syncAccount(env, 'u1')
      await asWritten(state.db)
      expect(only()).toMatchObject({
        result: 'won',
        cost: 6,
        payout: 17,
        pnl: 10.9,
      })
    })

    it('one sold in full is closed with its profit, before and after its market settles', async () => {
      stored('open', null, [15, 4.5, null, null])
      state.fills = whole
      await sync.syncAccount(env, 'u1')
      await asWritten(state.db)
      const closed = {
        status: 'closed',
        result: null,
        contracts: 20,
        cost: 6,
        payout: 9.5,
        pnl: 3.4,
        sold: 20,
        settled_at: '2026-10-02T03:00:00Z',
      }
      expect(only()).toMatchObject(closed)
      state.settlements = [settlement(20, 10.5, 'no')]
      state.markets.S = { ...market('S'), result: 'no' }
      await sync.syncAccount(env, 'u1')
      await asWritten(state.db)
      expect(only()).toMatchObject(closed)
    })

    it('waits for a sale’s fill, then takes its profit', async () => {
      stored('open', null, [15, 4.5, null, null])
      state.fills = part
      await sync.syncAccount(env, 'u1')
      await asWritten(state.db)
      expect(only()).toMatchObject({
        status: 'closed',
        pnl: null,
        reconciled_at: null,
      })
      state.fills = whole
      await sync.syncAccount(env, 'u1')
      await asWritten(state.db)
      expect(only()).toMatchObject({ pnl: 3.4 })
    })

    it.each([
      ['partly', part, [20, 9, 0, -9.1], { result: 'lost', pnl: -4.1 }],
      ['fully', whole, [20, 16.5, 0, -16.6], { result: null, pnl: 3.4 }],
    ] as const)(
      'corrects an old one %s sold, once',
      async (_name, fills, was, now) => {
        stored('settled', 'lost', [...was])
        state.fills = [...fills]
        await sync.syncAccount(env, 'u1')
        await asWritten(state.db)
        expect(only()).toMatchObject({ ...now, cost: 6 })
        const after = only()
        state.fills = []
        await sync.syncAccount(env, 'u1')
        await asWritten(state.db)
        expect(only()).toEqual(after)
      },
    )

    it.each([
      ['a different count', [21, 9, 0, -9.1]],
      ['a different cost', [20, 8.5, 0, -8.6]],
      ['different fees', [20, 9, 0, -9.5]],
    ])('leaves one alone when its fills say %s', async (_name, was) => {
      stored('settled', 'lost', was)
      vi.spyOn(console, 'warn').mockImplementation(() => {})
      state.fills = part
      await sync.syncAccount(env, 'u1')
      await asWritten(state.db)
      expect(only()).toMatchObject({
        status: 'settled',
        result: 'lost',
        contracts: was[0],
        cost: was[1],
        pnl: was[3],
        sold: null,
      })
    })

    const between = (result: string, value: number | null) =>
      sqlite.run(
        `INSERT INTO kalshi_markets (ticker,event_ticker,title,result,settlement_value,updated_at) VALUES ('S','E','S','${result}',${value},'x')`,
      )

    it.each([
      [
        'fully',
        whole,
        [20, 16.5, 0, -16.6],
        null,
        { status: 'closed', result: null, pnl: 3.4 },
      ],
      [
        'partly',
        part,
        [20, 9, 0, -9.1],
        0.7,
        { status: 'settled', result: 'void', pnl: 6.4 },
      ],
    ] as const)(
      'corrects one that settled in between, %s sold',
      async (_name, fills, was, value, now) => {
        stored('settled', 'void', [...was])
        between('scalar', value)
        state.fills = [...fills]
        await sync.syncAccount(env, 'u1')
        await asWritten(state.db)
        expect(only()).toMatchObject(now)
      },
    )

    it.each([
      ['its market says otherwise', 'no', 0],
      ['what it settled at isn’t known', 'scalar', null],
    ])(
      'leaves one settled in between alone when %s',
      async (_n, result, value) => {
        stored('settled', 'void', [20, 9, 0, -9.1])
        between(result, value)
        vi.spyOn(console, 'warn').mockImplementation(() => {})
        state.fills = part
        const { reconciled_at: _, ...before } = only()
        await sync.syncAccount(env, 'u1')
        await asWritten(state.db)
        expect(only()).toMatchObject(before)
      },
    )
  })

  it('stops the run on a rate limit, reports any other prediction error, and records a failed sync', async () => {
    state.positions = [
      { ticker: 'A', position_fp: '1', market_exposure_dollars: '0.5' },
      { ticker: 'B', position_fp: '1', market_exposure_dollars: '0.5' },
    ]
    state.marketError = new KalshiError(429, 'Kalshi 429')
    const limited = await sync.syncAccount(env, 'u1')
    await asWritten(state.db)
    expect(limited).toEqual({ open: 2, settled: 0 })
    expect(predictionRows()).toHaveLength(0)
    expect(account()).toMatchObject({
      status: 'ok',
      last_error: 'Kalshi asked us to slow down; the rest syncs shortly.',
    })
    expect(state.reports).toEqual([])

    state.marketError = new Error('bad market')
    state.markets = {}
    await sync.syncAccount(env, 'u1')
    await asWritten(state.db)
    expect(state.reports).toEqual(['kalshi', 'kalshi'])
    expect(account().status).toBe('ok')

    state.positions = []
    state.marketError = null
    state.fillsError = new Error('fills down')
    sqlite.run(
      "INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('u1~UNDATED','u1','UNDATED','single','yes','U',1,1,'open','2026-10-01T00:00:00Z','2026-10-01T00:00:00Z')",
    )
    await sync.syncAccount(env, 'u1')
    await asWritten(state.db)
    expect(state.reports).toContain('kalshi')
    const undated = predictionRows().find(
      (row) => row.market_ticker === 'UNDATED',
    )
    expect(undated?.traded_at).toBeNull()

    vi.spyOn(
      await import('@/lib/kalshi/client'),
      'openPositions',
    ).mockRejectedValueOnce(new Error('kalshi down'))
    await expect(sync.syncAccount(env, 'u1')).rejects.toThrow('kalshi down')
    expect(account().status).toBe('error')
    expect(account().last_error).toContain('kalshi down')
  })

  it('lists accounts due a sync, oldest first', async () => {
    sqlite.run(
      "INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('u2','W','w@example.com',1,0,0)",
    )
    const recent = new Date(Date.now() + 60_000).toISOString()
    sqlite.run(
      `INSERT INTO kalshi_accounts (viewer_id,key_id,key_type,key_ciphertext,key_iv,scopes,status,connected_at,synced_at) VALUES ('u2','k','ed25519','c','i','[]','ok','2026-10-01T00:00:00Z','${recent}')`,
    )
    expect(await sync.accountsDue(env, 60_000, 10)).toEqual(['u1'])
  })
})
