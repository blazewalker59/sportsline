import { describe, expect, it } from 'vitest'
import type { SharpPick } from '@/lib/sharp/queries'
import type { Caller } from '@/lib/agents/tokens'
import type { CloudflareEnv, Database } from '@/lib/db'
import { agentPick, priceField } from '@/lib/agents/format'
import { sportslineTools } from '@/lib/agents/tools'

const single: SharpPick = {
  id: '2026-10-07:1',
  day: '2026-10-07',
  rank: 1,
  kind: 'single',
  league: 'nhl',
  gameId: 'gm_1',
  startsAt: '2026-10-08T02:00:00Z',
  marketTicker: 'KXNHLGAME-26OCT07EDMANA-EDM',
  side: 'yes',
  marketKind: 'moneyline',
  title: 'EDM win',
  gameLabel: 'EDM @ ANA',
  gameTitle: 'Edmonton vs Anaheim',
  fair: 0.585,
  price: 0.54,
  fee: 0.02,
  edge: 0.025,
  evPerDollar: 0.0446,
  grade: 'edge',
  sources: [{ source: 'pinnacle', prob: 0.5853 }],
  legs: null,
  form: { lean: 1, note: 'EDM 3-0' },
  worthItUnder: null,
  currentPrice: 0.56,
  currentEdge: 0.005,
  checkedAt: null,
  closingPrice: null,
  result: null,
  createdAt: '2026-10-07T14:00:00Z',
}

describe('find_bet wording', () => {
  it('keeps the wire name and calls the offer a trend pick', () => {
    const caller: Caller = {
      tokenId: 't',
      agentName: 'Grok',
      viewerId: 'v',
      scopes: ['read'],
      kind: 'agent',
    }
    const tools = sportslineTools({} as CloudflareEnv, {} as Database, caller)
    const find = tools.find((t) => t.name === 'find_bet')
    const record = tools.find((t) => t.name === 'get_bet_record')
    expect(find).toMatchObject({
      name: 'find_bet',
      title: 'Find a trend pick',
    })
    expect(find?.description.startsWith('A trend pick on demand')).toBe(true)
    expect(record).toMatchObject({
      name: 'get_bet_record',
      title: 'Trend pick record',
    })
    expect(record?.description).not.toContain('bets')
  })
})

describe('agentPick', () => {
  it('reads prices in cents and chances in points, with the Kalshi link', () => {
    expect(agentPick(single)).toMatchObject({
      pick: 'EDM win',
      game: 'EDM @ ANA',
      grade: 'edge',
      priceCents: 54,
      feeCents: 2,
      fairPct: 58.5,
      edgePoints: 2.5,
      evPerDollarPct: 4.5,
      form: 'EDM 3-0',
      side: 'yes',
      marketTicker: 'KXNHLGAME-26OCT07EDMANA-EDM',
      sources: [{ source: 'pinnacle', fairPct: 58.5 }],
      nowCents: 56,
      edgeNowPoints: 0.5,
      closingCents: null,
    })
    expect(agentPick(single)).toHaveProperty(
      'kalshiUrl',
      'https://kalshi.com/markets/kxnhlgame/edmonton-vs-anaheim/KXNHLGAME-26OCT07EDMANA',
    )
  })
})

describe('prices in the Viewer’s unit', () => {
  it('name their unit, and drop the fee a multiplier already counts', () => {
    const p = agentPick(single, 'multiplier')
    expect(p).toMatchObject({
      priceMultiplier: 1.79,
      nowMultiplier: 1.72,
      closingMultiplier: null,
    })
    expect(p).not.toHaveProperty('priceCents')
    expect(p).not.toHaveProperty('feeCents')
    expect(agentPick(single)).toMatchObject({ priceCents: 54, feeCents: 2 })
  })

  it('reads a combo threshold as the least it should pay', () => {
    expect(priceField('multiplier', 'worthItAtLeast', 0.25)).toEqual({
      worthItAtLeastMultiplier: 3.7,
    })
    expect(priceField('cents', 'worthItUnder', 0.25)).toEqual({
      worthItUnderCents: 25,
    })
  })
})
