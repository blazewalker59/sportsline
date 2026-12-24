import { describe, expect, it } from 'vitest'
import { fingerprintOf, isAdmin, messageOf } from '@/lib/ops/errors'
import { isFailing, isStale } from '@/lib/ops/jobs'

describe('grouping errors', () => {
  it('groups the same failure across ids, numbers and quoted values', () => {
    const a = fingerprintOf('kalshi', 'Kalshi 429 for "KXNFLGAME-26OCT05KCBUF"')
    const b = fingerprintOf('kalshi', 'Kalshi 503 for "KXMLBGAME-26OCT04SDMIL"')
    expect(a).toBe(b)
    expect(fingerprintOf('espn', 'ESPN 401')).not.toBe(
      fingerprintOf('kalshi', 'ESPN 401'),
    )
    expect(
      fingerprintOf('job', 'gm_497d7defc3f64cf68ff8 failed after 3 tries'),
    ).toBe('job:gm_# failed after # tries')
  })

  it('groups one Source refusing across its paths and queries', () => {
    const espn = (league: string) =>
      fingerprintOf(
        'schedule',
        `ESPN 403 for https://site.api.espn.com/apis/site/v2/sports/${league}/scoreboard?dates=20261219`,
      )
    expect(espn('football/nfl')).toBe(espn('basketball/nba'))
    expect(espn('football/nfl')).toBe(
      'schedule:ESPN # for https://site.api.espn.com/…',
    )
    const nhl = (kind: string, season: string) =>
      fingerprintOf(
        'job:roster',
        `NHL 400 for https://api.nhle.com/stats/rest/en/${kind}/bios?limit=-1&cayenneExp=seasonId=${season}`,
      )
    expect(nhl('skater', '20252026')).toBe(nhl('goalie', '20262027'))
    // Different hosts stay different kinds.
    expect(espn('football/nfl')).not.toBe(
      fingerprintOf(
        'schedule',
        'ESPN 403 for https://sports.core.api.espn.com/v2/sports/football/leagues/nfl/events/1/plays',
      ),
    )
  })

  it('reads a message from anything thrown', () => {
    expect(messageOf(new Error('boom'))).toBe('boom')
    expect(messageOf('plain')).toBe('plain')
    expect(messageOf({ code: 1 })).toBe('{"code":1}')
  })
})

describe('job heartbeats', () => {
  const now = Date.parse('2026-10-05T12:00:00Z')
  it('call a job stale with no success in twice its interval', () => {
    const job = { everyMs: 60_000, lastStartedAt: null }
    expect(isStale({ ...job, lastOkAt: '2026-10-05T11:59:00Z' }, now)).toBe(
      false,
    )
    expect(isStale({ ...job, lastOkAt: '2026-10-05T11:57:30Z' }, now)).toBe(
      true,
    )
    expect(isStale({ ...job, lastOkAt: null }, now)).toBe(true)
  })
})

describe('failing jobs', () => {
  it('are those whose last run failed after their last success', () => {
    expect(isFailing({ lastOkAt: null, lastErrorAt: null })).toBe(false)
    expect(
      isFailing({ lastOkAt: null, lastErrorAt: '2026-12-19T19:21:00Z' }),
    ).toBe(true)
    expect(
      isFailing({
        lastOkAt: '2026-12-17T08:43:00Z',
        lastErrorAt: '2026-12-19T19:21:00Z',
      }),
    ).toBe(true)
    expect(
      isFailing({
        lastOkAt: '2026-12-19T19:30:00Z',
        lastErrorAt: '2026-12-19T19:21:00Z',
      }),
    ).toBe(false)
  })
})

describe('admins', () => {
  it('match by email, ignoring case', () => {
    const env = { ADMIN_ADDRESSES: 'admin@example.com' }
    expect(isAdmin(env, 'Admin@Example.com')).toBe(true)
    expect(isAdmin(env, 'someone@else.com')).toBe(false)
    expect(isAdmin({}, 'admin@example.com')).toBe(false)
  })

  it('are nobody when the secret is missing or empty', () => {
    for (const ADMIN_ADDRESSES of [undefined, '', ' ', ',', ' , ']) {
      expect(isAdmin({ ADMIN_ADDRESSES }, 'admin@example.com')).toBe(false)
      expect(isAdmin({ ADMIN_ADDRESSES }, '')).toBe(false)
      expect(isAdmin({ ADMIN_ADDRESSES }, null)).toBe(false)
    }
  })
})
