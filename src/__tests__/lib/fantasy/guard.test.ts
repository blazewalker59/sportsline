/**
 * Lineup guard's rules (docs/adr/0018): who counts as out, who can take
 * their place and by when, and when that's worth an Alert.
 */

import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { caseLineup } from '../../helpers/lineupCases'
import type { BestCase, CaseMan } from '../../helpers/lineupCases'
import type { GuardRead, GuardTold } from '@/lib/fantasy/guard'
import { bestLineup, isOut } from '@/lib/fantasy/best'
import {
  ALERTS_A_PERIOD,
  currentGuard,
  guardAlert,
  lineupGuard,
} from '@/lib/fantasy/guard'

const HOUR = 3_600_000
/** Friday, January 8, 2027, 6:49 PM Eastern. */
const NOW = Date.parse('2027-01-08T23:49:00Z')
const at = (time: string) => Date.parse(`2027-01-${time}:00Z`)
const T730 = at('09T00:30')
const T800 = at('09T01:00')
const T900 = at('09T02:00')

const man = (
  id: number,
  name: string,
  slot: number,
  startsAt: number | null,
  to: Array<number>,
  over: Partial<CaseMan> = {},
): CaseMan => ({
  id,
  name,
  slot,
  games: startsAt === null ? [] : [{ startsAt, tbd: false }],
  average: 30,
  to,
  ...over,
})
const OUT = { injury: 'OUT' }
const booker = (over: Partial<CaseMan> = OUT) =>
  man(1, 'Devin Booker', 1, T800, [0, 5, 11, 12], over)
const maxey = (over: Partial<CaseMan> = {}) =>
  man(2, 'Tyrese Maxey', 12, T730, [0, 1, 5, 11], over)
const brunson = man(3, 'Jalen Brunson', 0, T730, [1, 5, 11, 12])

const guardOf = (
  rows: Array<CaseMan>,
  change: (l: ReturnType<typeof caseLineup>['lineup']) => void = () => {},
  now = NOW,
) => {
  const { lineup, owned } = caseLineup({ rows, owned: [] })
  lineup.adds = { open: true, until: new Date(T730).toISOString() }
  change(lineup)
  return lineupGuard(lineup, owned, now)
}
const iso = (t: number) => new Date(t).toISOString()

describe('the same choice as Quick lineup', () => {
  const cases = JSON.parse(
    readFileSync(
      join(process.cwd(), 'native/tests/fixtures/lineup-best.json'),
      'utf8',
    ),
  ) as Array<BestCase>

  it('picks what the shared cases say', () => {
    expect(cases.length).toBeGreaterThan(100)
    expect(cases.filter((c) => c.steps.length > 2).length).toBeGreaterThan(20)
    for (const c of cases) {
      const { lineup, owned } = caseLineup(c)
      expect(
        bestLineup(lineup, owned, c.now)!.map((s) => [s.espnId, s.toSlotId]),
      ).toEqual(c.steps)
    }
  })
})

describe('who is out', () => {
  it('counts only a status that means they won’t play', () => {
    for (const s of [
      'OUT',
      'SUSPENSION',
      'INJURY_RESERVE',
      'SEVEN_DAY_DL',
      'TEN_DAY_DL',
      'FIFTEEN_DAY_DL',
      'SIXTY_DAY_DL',
      'TEN_DAY_IL',
      'PATERNITY',
      'BEREAVEMENT',
    ])
      expect(isOut(s), s).toBe(true)
    for (const s of [
      null,
      undefined,
      '',
      'ACTIVE',
      'PROBABLE',
      'QUESTIONABLE',
      'DOUBTFUL',
      'DAY_TO_DAY',
      'DTD',
      'SOMETHING_NEW',
    ])
      expect(isOut(s), String(s)).toBe(false)
    expect(guardOf([booker({ injury: 'QUESTIONABLE' }), maxey()])).toBeNull()
    expect(guardOf([booker({ injury: 'DOUBTFUL' }), maxey()])).toBeNull()
  })

  it('needs a Game to come, and a place not yet locked', () => {
    expect(guardOf([booker(), maxey()])).not.toBeNull()
    expect(guardOf([booker({ ...OUT, games: [] }), maxey()])).toBeNull()
    expect(guardOf([booker({ ...OUT, locked: true }), maxey()])).toBeNull()
    // Begun by the schedule, though ESPN hasn't locked them yet.
    const begun = [{ startsAt: NOW - 1, tbd: false }]
    expect(guardOf([booker({ ...OUT, games: begun }), maxey()])).toBeNull()
    // No start time, so no time to say.
    const tbd = [{ startsAt: T800, tbd: true }]
    expect(guardOf([booker({ ...OUT, games: tbd }), maxey()])).toBeNull()
    // The bench and IR aren't starting.
    expect(guardOf([brunson, maxey(OUT)])).toBeNull()
    expect(guardOf([brunson, { ...booker(), slot: 13 }])).toBeNull()
  })

  it('can’t be told without the schedule, or on another day', () => {
    expect(
      guardOf([booker(), maxey()], (l) => {
        l.rows[1].player!.games = null
      }),
    ).toBeUndefined()
    expect(
      guardOf([booker(), maxey()], (l) => {
        l.period = { period: 2, date: null }
      }),
    ).toBeNull()
    expect(
      guardOf([booker(), maxey()], (l) => {
        l.editable = false
      }),
    ).toBeNull()
  })
})

describe('who takes their place, and by when', () => {
  it('names the replacement and the first lock of the two', () => {
    expect(guardOf([brunson, booker(), maxey()])).toEqual({
      period: 1,
      locksAt: iso(T730),
      out: [
        {
          espnId: 1,
          name: 'Devin Booker',
          slot: 'SG',
          injury: 'OUT',
          locksAt: iso(T730),
          in: { espnId: 2, name: 'Tyrese Maxey' },
        },
      ],
    })
    // The other way round it's Booker's own Game.
    const late = maxey({ games: [{ startsAt: T900, tbd: false }] })
    expect(guardOf([booker(), late])!.locksAt).toBe(iso(T800))
  })

  it('never names someone out, locked, begun, off or who can’t play there', () => {
    for (const over of [
      OUT,
      { locked: true },
      { games: [] },
      { games: [{ startsAt: NOW - 1, tbd: false }] },
      { to: [4] },
    ])
      expect(guardOf([booker(), maxey(over)])!.out[0].in).toBeNull()
  })

  it('follows a chain to whoever comes off the bench', () => {
    // Barnes can only be a forward; Mobley moves over to center.
    const g = guardOf([
      man(5, 'Evan Mobley', 3, T730, [4, 12]),
      man(4, 'Karl-Anthony Towns', 4, T730, [3, 12], OUT),
      man(6, 'Scottie Barnes', 12, T800, [3]),
    ])!
    expect(g.out.map((p) => [p.name, p.in?.name])).toEqual([
      ['Karl-Anthony Towns', 'Scottie Barnes'],
    ])
    expect(g.locksAt).toBe(iso(T730))
  })

  it('says which of several has no one', () => {
    const g = guardOf([
      booker(),
      man(7, 'Jaden McDaniels', 6, T900, [3, 12], OUT),
      maxey(),
    ])!
    expect(g.out.map((p) => [p.name, p.in?.name ?? null])).toEqual([
      ['Devin Booker', 'Tyrese Maxey'],
      ['Jaden McDaniels', null],
    ])
    expect(g.locksAt).toBe(iso(T730))
  })

  it('without one, counts to when an add would stop counting', () => {
    const alone = [booker(), maxey({ to: [4] })]
    // By the day, an add counts until the day's first Game.
    expect(guardOf(alone)!.locksAt).toBe(iso(T730))
    // In football, until their own.
    expect(
      guardOf(alone, (l) => {
        l.adds = { open: true, until: null }
      })!.locksAt,
    ).toBe(iso(T800))
    // An add would land tomorrow: there's nothing to be done.
    expect(
      guardOf(alone, (l) => {
        l.adds = { open: false, until: iso(T730) }
      }),
    ).toBeNull()
    expect(
      guardOf(alone, (l) => {
        l.adds = { open: true, until: iso(NOW - 1) }
      }),
    ).toBeNull()
  })

  it('waits until the day before', () => {
    expect(guardOf([booker(), maxey()], undefined, NOW - 25 * HOUR)).toBeNull()
  })
})

describe('what’s kept', () => {
  const read = { asOf: iso(NOW), guard: guardOf([booker(), maxey()])! }
  it('isn’t shown once it’s old, or locked', () => {
    expect(currentGuard(read, NOW)).toBe(read.guard)
    expect(currentGuard(read, NOW + 11 * 60_000)).toBeNull()
    expect(currentGuard({ ...read, asOf: iso(T730) }, T730)).toBeNull()
    expect(currentGuard(null, NOW)).toBeNull()
  })
})

describe('the Alert', () => {
  const readOf = (rows: Array<CaseMan>, now = NOW): GuardRead => ({
    asOf: iso(now),
    period: 1,
    guard: guardOf(rows, undefined, now) ?? null,
    starting: rows.filter((r) => r.slot < 12).map((r) => r.id!),
    out: rows.filter((r) => isOut(r.injury)).map((r) => r.id!),
  })
  const alertOf = (
    rows: Array<CaseMan>,
    told: GuardTold | null = null,
    now = NOW,
    leagueName: string | null = null,
  ) =>
    guardAlert({
      leagueRowId: 'u1~basketball~9',
      leagueName,
      read: readOf(rows, now),
      told,
      now,
    })
  const says = (
    a: ReturnType<typeof guardAlert>,
    zone = 'America/New_York',
  ) => {
    const m = a!.message(zone)
    return [m.title, m.body, ...(m.quiet ? ['quiet'] : [])]
  }
  const rows = [brunson, booker(), maxey()]
  const first = alertOf(rows)!

  it('says who’s out, who can start and when it locks', () => {
    expect(says(first)).toEqual([
      'FANTASY · Booker is out',
      'Maxey can start. Locks 7:30 PM.',
    ])
    expect(first.message('America/Los_Angeles').body).toContain('4:30 PM.')
    expect(first.message(null).body).toContain('7:30 PM ET.')
    expect(first.message(null)).toMatchObject({
      url: '/?scope=fantasy&matchup=u1~basketball~9&lineup=1',
      tag: 'lineup-u1~basketball~9',
    })
    // Apple gives up on it at the lock.
    expect(first.ttlSeconds).toBe(41 * 60)
    expect(says(alertOf(rows, null, NOW, 'Hardwood Heroes'))[1]).toBe(
      'Hardwood Heroes · Maxey can start. Locks 7:30 PM.',
    )
    expect(says(alertOf([booker(), maxey({ to: [4] })]))[1]).toBe(
      'No one on your bench can start. Locks 7:30 PM.',
    )
  })

  it('names several, and counts more than three', () => {
    const more = [
      booker(),
      man(8, 'Jaren Jackson Jr.', 3, T900, [12], OUT),
      maxey(),
    ]
    expect(says(alertOf(more))).toEqual([
      'FANTASY · Booker and Jackson are out',
      'Maxey can start. Locks 7:30 PM.',
    ])
    const four = [0, 1, 2, 3].map((s) =>
      man(20 + s, `A Man${s}`, s, T900, [12], OUT),
    )
    expect(says(alertOf(four))[0]).toBe('FANTASY · 4 starters are out')
  })

  it('comes in the last two hours, and never at or after the lock', () => {
    expect(alertOf(rows, null, T730 - 2 * HOUR - 1)).toBeNull()
    expect(alertOf(rows, null, T730 - 2 * HOUR)).not.toBeNull()
    expect(alertOf(rows, null, T730 - 60_000)).toBeNull()
    expect(alertOf(rows, null, T730)).toBeNull()
  })

  it('is sent once, whatever else moves', () => {
    expect(alertOf(rows, first.told, NOW + 120_000)).toBeNull()
    // A better one turns up: it's still the same news.
    const white = man(9, 'Derrick White', 12, T900, [1], { average: 50 })
    expect(alertOf([...rows, white], first.told)).toBeNull()
    // The one it named locks: his place can still be filled, but they know.
    const locked = [brunson, booker(), maxey({ locked: true }), white]
    expect(alertOf(locked, first.told)).toBeNull()
  })

  it('comes again when someone else is out, or the one it named is', () => {
    const both = [{ ...brunson, ...OUT }, booker(), maxey()]
    expect(says(alertOf(both, first.told))[0]).toBe(
      'FANTASY · Brunson and Booker are out',
    )
    const white = man(9, 'Derrick White', 12, T900, [1])
    const named = alertOf([brunson, booker(), maxey(OUT), white], first.told)
    expect(says(named)).toEqual([
      'FANTASY · Booker is out',
      'White can start. Locks 8:00 PM.',
    ])
  })

  it('comes again when there’s someone where there was no one', () => {
    const none = alertOf([booker(), maxey(OUT)])!
    expect(none.told.open).toEqual([1])
    expect(says(alertOf([booker(), maxey()], none.told))[1]).toContain(
      'Maxey can start',
    )
  })

  it('is quietly put right when they’re cleared, once', () => {
    const cleared = alertOf(
      [brunson, booker({ injury: 'QUESTIONABLE' }), maxey()],
      first.told,
    )!
    expect(says(cleared)).toEqual([
      'FANTASY · Booker is no longer out',
      '',
      'quiet',
    ])
    expect(alertOf([brunson, booker({}), maxey()], cleared.told)).toBeNull()
    // Out again after all: news.
    expect(says(alertOf(rows, cleared.told))[0]).toBe('FANTASY · Booker is out')
  })

  it('is quietly put right when they’ve been replaced on ESPN', () => {
    const fixed = [brunson, { ...maxey(), slot: 1 }, { ...booker(), slot: 12 }]
    expect(says(alertOf(fixed, first.told))).toEqual([
      'FANTASY · Booker isn’t starting',
      '',
      'quiet',
    ])
    // After the lock nothing is put right.
    expect(alertOf(fixed, first.told, T730)).toBeNull()
  })

  it('leaves out one of two who’s cleared, without a sound', () => {
    const white = man(9, 'Derrick White', 12, T900, [0], { average: 20 })
    const two = alertOf([{ ...brunson, ...OUT }, booker(), maxey(), white])!
    expect(two.told.open).toEqual([])
    expect(says(alertOf([...rows, white], two.told))).toEqual([
      'FANTASY · Booker is out',
      'Maxey can start. Locks 7:30 PM.',
      'quiet',
    ])
  })

  it('says nothing once he’s locked in, and stops after four', () => {
    expect(
      alertOf([brunson, booker({ ...OUT, locked: true }), maxey()], first.told),
    ).toBeNull()
    const often = { ...first.told, out: [], sent: ALERTS_A_PERIOD }
    expect(alertOf(rows, often)).toBeNull()
    // Another day starts afresh.
    expect(alertOf(rows, { ...often, period: 0 })).not.toBeNull()
  })
})
