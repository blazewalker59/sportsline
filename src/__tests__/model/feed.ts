/**
 * The fake Source's replies for the LiveGame model: a minimal MLB StatsAPI
 * live feed (what src/lib/sources/mlb parses), built from a tiny list of
 * plate appearances. Each one is the top of the 1st; a run scores when its
 * away score is above the one before it.
 */

import type { MlbFeed } from '@/lib/sources/mlb/feed'

export const GAME_PK = 4242

export interface FakePlay {
  /** The plate appearance's index: its Source key is `pa:<index>`. */
  index: number
  event: 'Flyout' | 'Single' | 'Home Run'
  /** The away score after it. */
  awayScore: number
}

export interface FakeGame {
  readonly plays: ReadonlyArray<FakePlay>
  readonly final: boolean
}

const EVENT_TYPE: Record<FakePlay['event'], string> = {
  Flyout: 'field_out',
  Single: 'single',
  'Home Run': 'home_run',
}

const BATTER = { id: 99, fullName: 'Aaron Judge' }
const PITCHER = { id: 77, fullName: 'Brayan Bello' }

export function feedOf(game: FakeGame): MlbFeed {
  const runs = game.plays.at(-1)?.awayScore ?? 0
  return {
    gamePk: GAME_PK,
    metaData: { wait: 10 },
    gameData: {
      status: game.final
        ? {
            abstractGameState: 'Final',
            codedGameState: 'F',
            detailedState: 'Final',
          }
        : {
            abstractGameState: 'Live',
            codedGameState: 'I',
            detailedState: 'In Progress',
          },
      datetime: {
        dateTime: '2026-10-08T17:00:00Z',
        officialDate: '2026-10-08',
      },
      teams: {
        away: { id: 147, name: 'New York Yankees', abbreviation: 'NYY' },
        home: { id: 111, name: 'Boston Red Sox', abbreviation: 'BOS' },
      },
      players: { ID99: BATTER, ID77: PITCHER },
    },
    liveData: {
      plays: {
        allPlays: game.plays.map((p, i) => ({
          atBatIndex: p.index,
          result: {
            type: 'atBat',
            event: p.event,
            eventType: EVENT_TYPE[p.event],
            description: `Aaron Judge: ${p.event}`,
            awayScore: p.awayScore,
            homeScore: 0,
            rbi: p.awayScore - (game.plays[i - 1]?.awayScore ?? 0),
            isOut: p.event === 'Flyout',
          },
          about: {
            atBatIndex: p.index,
            halfInning: 'top',
            inning: 1,
            startTime: `2026-10-08T17:0${p.index}:00.000Z`,
            endTime: `2026-10-08T17:0${p.index}:30.000Z`,
            isComplete: true,
          },
          count: { balls: 0, strikes: 0, outs: 0 },
          matchup: { batter: BATTER, pitcher: PITCHER },
          runners: [],
          playEvents: [],
        })),
      },
      linescore: {
        currentInning: 1,
        inningHalf: 'Top',
        inningState: 'Top',
        teams: { away: { runs }, home: { runs: 0 } },
      },
    },
  } as MlbFeed
}
