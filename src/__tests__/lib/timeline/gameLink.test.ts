import { describe, expect, it } from 'vitest'
import { gen, property } from '@anomaly/tear/pbt'
import { propTest } from '@anomaly/tear/pbt/vitest'
import type { PaneDetail } from '@/lib/timeline/gameLink'
import { detailParam, gameSearch, parseDetail } from '@/lib/timeline/gameLink'
import { sportsDayOf } from '@/lib/model/sportsDay'

describe('gameSearch', () => {
  it('opens the Game today, or on its past day, and drops any open detail', () => {
    const today = sportsDayOf(new Date())
    expect(gameSearch('g1', today)).toEqual({ game: 'g1' })
    expect('detail' in gameSearch('g1', today)).toBe(true)
    expect(gameSearch('g1', '2020-01-01')).toEqual({
      game: 'g1',
      day: '2020-01-01',
    })
  })
})

describe('the detail param', () => {
  propTest(
    'round-trips any open detail',
    property(
      gen.oneOf<PaneDetail>([
        gen
          .stringOf(gen.constantFrom('A', 'K', '9', ':', '-'), {
            minLength: 1,
            maxLength: 10,
          })
          .map((id): PaneDetail => ({ kind: 'prediction', id })),
        gen
          .record({
            leagueId: gen.constantFrom('espn-123', 'sleeper-9', 'espn-7'),
            teamId: gen.option(gen.int({ min: 0, max: 20 })),
          })
          .map(({ leagueId, teamId }): PaneDetail =>
            teamId === null
              ? { kind: 'matchup', leagueId }
              : { kind: 'matchup', leagueId, teamId },
          ),
      ]),
      (detail, cx) => {
        cx.collect(detail.kind)
        expect(parseDetail(detailParam(detail)), 'round trip').toEqual(detail)
      },
    ),
  )

  it.each([undefined, '', 'prediction:', 'matchup:', 'game:g1', 'nonsense'])(
    'reads %o as nothing open',
    (value) => {
      expect(parseDetail(value)).toBeNull()
    },
  )
})
