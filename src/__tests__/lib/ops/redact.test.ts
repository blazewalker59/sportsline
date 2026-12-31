/** What of an error the admin screen may show (docs/adr/0018). */

import { describe, expect, it } from 'vitest'
import { redactDetails, redactMessage, safeContext } from '@/lib/ops/redact'

describe('an error’s message', () => {
  it.each([
    [
      'Kalshi 404 for /portfolio/positions?ticker=KXNBA-26DEC28NYK: {"a":1}',
      'Kalshi 404 for /…',
    ],
    [
      'Failed query: insert into "predictions" values (?)\nparams: u1,KXNBA,250',
      'Failed query: insert into “…” values (',
    ],
    ['No market KXNFLGAME-26DEC28KCDEN-KC at $250.50', 'No market # at #'],
    [
      'ESPN 401 for https://fantasy.espn.com/leagues/482',
      'ESPN 401 for fantasy.espn.com',
    ],
    ['No league "Dynasty Bros" for sam@example.com', 'No league “…” for …'],
    ['Kalshi 400 for /orders: Lakers to win is closed', 'Kalshi 400 for /…'],
    ['tm_ab12 and gm_x9 are gone', '# and # are gone'],
    [
      'Web Push 410 Unregistered from fcm.googleapis.com',
      'Web Push 410 Unregistered from fcm.googleapis.com',
    ],
    ["Couldn’t read; can't retry", "Couldn’t read; can't retry"],
    ['{"secret":1}', 'Error'],
  ])('%s', (message, shown) => {
    expect(redactMessage(message)).toBe(shown)
  })
})

describe('an error’s details', () => {
  it('are where in the code it happened, and nothing else', () => {
    expect(
      redactDetails({
        viewerId: 'u1',
        path: '/players/pl_1',
        gameId: 'gm_1',
        step: 'fills',
        fn: 'gm_1',
        stack: [
          'Error: stake 250',
          '    at read (index.js:120:11)',
          '    at async Object.sync (https://sportsline.dev/assets/a-1b.js?x=1:3:4)',
          'load@https://sportsline.dev/assets/main-9.js:5:6',
          'params: u1,250',
        ].join('\n'),
      }),
    ).toBe(
      'step: fills\nread index.js:120:11\nObject.sync a-1b.js:3:4\nload main-9.js:5:6',
    )
    expect(redactDetails({ viewerId: 'u1' })).toBeNull()
    expect(redactDetails(null)).toBeNull()
  })
})

describe('what’s kept of a report', () => {
  it('is where and how often, never whose or what', () => {
    expect(
      safeContext({
        viewerId: 'u1',
        id: 'u1~KXNBA-26DEC28NYK',
        what: 'KXNBA-26DEC28NYK',
        step: 'fills',
        kind: 'Dynasty Bros 7',
        league: 'nba',
        gameId: 'gm_ab12',
        sportsDay: '2026-12-28',
        errors: 3,
        job: 'espn:u1',
        path: '/api/v1/predictions/u1~KXNBA-26DEC28NYK/cash-out?x=sam',
        lastError: 'No league "Dynasty Bros"',
        stack: 'Error: Dynasty Bros\n    at read (index.js:120:11)',
      }),
    ).toEqual({
      step: 'fills',
      league: 'nba',
      gameId: 'gm_ab12',
      sportsDay: '2026-12-28',
      errors: 3,
      job: 'espn',
      path: '/api/v1/predictions/…/cash-out',
      stack: 'read index.js:120:11',
    })
  })

  it('can be shown from what was kept as from what was thrown', () => {
    const thrown = {
      step: 'fills',
      stack: 'Error: x\n    at a.js:1:2\nb@c.js:3:4',
    }
    expect(redactDetails(safeContext(thrown))).toBe(redactDetails(thrown))
  })
})
