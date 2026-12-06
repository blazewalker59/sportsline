/**
 * Typed payloads (docs/adr/0013, "Typed payloads"): every Play and
 * Situation the League adapters make from recorded Source data, stored and
 * read back as the API sends it, fits its League's schema exactly (no
 * field the schema doesn't name, none of the wrong type), and each item's
 * `headline` and `summary` are what the web's cards show.
 */

import { describe, expect, it } from 'vitest'
import mlbFinal from '../../fixtures/mlb/final-849848.json'
import mlbLive from '../../fixtures/mlb/live-849844.json'
import nbaFinal from '../../fixtures/nba/final-401859964.json'
import cbbFinal from '../../fixtures/cbb/final-401906774.json'
import nflSummary from '../../fixtures/nfl/live-401872964.json'
import nflPlays from '../../fixtures/nfl/live-401872964-plays.json'
import cfbSummary from '../../fixtures/cfb/final-401856704.json'
import cfbPlays from '../../fixtures/cfb/final-401856704-plays.json'
import nhlFinalPbp from '../../fixtures/nhl/pbp-2026020009.json'
import nhlFinalBox from '../../fixtures/nhl/box-2026020009.json'
import nhlLivePbp from '../../fixtures/nhl/pbp-2026020015.json'
import nhlLiveBox from '../../fixtures/nhl/box-2026020015.json'
import type { MlbFeed } from '@/lib/sources/mlb/feed'
import type { NbaSummary } from '@/lib/sources/nba/feed'
import type { NflCorePlays, NflSummary } from '@/lib/sources/nfl/feed'
import type { NhlBoxscore, NhlPlayByPlay } from '@/lib/sources/nhl/feed'
import type { GameSnapshot, League } from '@/lib/model/types'
import type { TimelineItem } from '@/lib/model/timeline'
import {
  gameSummarySchema,
  situationDetailSchema,
  timelineItemSchema,
} from '@/lib/api/schemas'
import { parseFeed } from '@/lib/sources/mlb/parse'
import { parseGame as parseBasketball } from '@/lib/sources/nba/parse'
import { parseGame as parseFootball } from '@/lib/sources/nfl/parse'
import { parseGame as parseHockey } from '@/lib/sources/nhl/parse'
import { HALVES } from '@/lib/sources/espn/common'
import {
  apiSituation,
  itemRow,
  storedSituation,
  toGameSummary,
  toTimelineItem,
} from '@/lib/live/rows'
import { notableLead, scoringHeadline } from '@/lib/timeline/chat'
import { scoringSummary } from '@/lib/timeline/sides'

const GAMES: Array<[string, League, GameSnapshot]> = [
  ['MLB final', 'mlb', parseFeed(mlbFinal as unknown as MlbFeed)],
  ['MLB live', 'mlb', parseFeed(mlbLive as unknown as MlbFeed)],
  ['NBA final', 'nba', parseBasketball(nbaFinal as unknown as NbaSummary)],
  [
    'CBB final',
    'cbb',
    parseBasketball(cbbFinal as unknown as NbaSummary, HALVES),
  ],
  [
    'NFL live',
    'nfl',
    parseFootball(
      nflSummary as unknown as NflSummary,
      nflPlays as unknown as NflCorePlays,
    ),
  ],
  [
    'CFB final',
    'cfb',
    parseFootball(
      cfbSummary as unknown as NflSummary,
      cfbPlays as unknown as NflCorePlays,
      'cfb',
    ),
  ],
  [
    'NHL final',
    'nhl',
    parseHockey(
      nhlFinalPbp as unknown as NhlPlayByPlay,
      nhlFinalBox as unknown as NhlBoxscore,
    ),
  ],
  [
    'NHL live',
    'nhl',
    parseHockey(
      nhlLivePbp as unknown as NhlPlayByPlay,
      nhlLiveBox as unknown as NhlBoxscore,
    ),
  ],
]

/** Every Player as a Sportsline id, as identity resolution would. */
function playerIds(snapshot: GameSnapshot): Map<string, string> {
  const ids = new Map<string, string>()
  for (const item of snapshot.items) {
    if (item.kind !== 'play') continue
    for (const p of [...item.involved, ...item.credits])
      ids.set(p.sourceId, `pl_${p.sourceId}`)
  }
  return ids
}

/** The items as the API sends them: stored rows, read back. */
function apiItems(league: League, snapshot: GameSnapshot): Array<TimelineItem> {
  const away = {
    id: 'tm_away',
    abbreviation: snapshot.away.abbreviation,
    logoUrl: null,
  }
  const home = {
    id: 'tm_home',
    abbreviation: snapshot.home.abbreviation,
    logoUrl: null,
  }
  const game = {
    gameId: 'gm_x',
    league,
    sourceGameId: snapshot.sourceGameId,
    sportsDay: snapshot.sportsDay,
    awayTeam: away,
    homeTeam: home,
  }
  const ids = playerIds(snapshot)
  return snapshot.items.map((item) =>
    toTimelineItem(itemRow(game, `gm_x~${item.key}`, item, ids), away, home),
  )
}

/** What the web's card shows as the big line and the "who did what". */
function webCard(item: TimelineItem) {
  const scoring = item.kind === 'overturn' || item.significance === 'scoring'
  return {
    headline: scoring ? scoringHeadline(item) : notableLead(item),
    summary: scoring ? scoringSummary(item) : null,
  }
}

describe.each(GAMES)('%s', (_name, league, snapshot) => {
  const items = apiItems(league, snapshot)

  it('sends every Play’s detail tagged with its League, fitting its schema exactly', () => {
    expect(items.length).toBeGreaterThan(0)
    for (const item of items) {
      // zod drops what a schema doesn't name: parsing changes nothing only
      // when every field is named and of the right type.
      expect(timelineItemSchema.parse(item)).toEqual(item)
      if (item.kind === 'milestone') expect(item.detail).toBeNull()
      else expect(item.detail?.league).toBe(league)
    }
  })

  it('sends the headline and summary the web’s card shows', () => {
    for (const item of items) {
      expect({ headline: item.headline, summary: item.summary }).toEqual(
        webCard(item),
      )
      if (item.significance === 'scoring')
        expect(item.headline).toEqual(expect.any(String))
      if (item.kind === 'milestone' || item.significance === 'routine')
        expect(item.headline).toBeNull()
    }
  })

  it('sends a live Situation tagged with its League, fitting its schema exactly', () => {
    const situation = apiSituation(
      league,
      storedSituation(snapshot.situation, playerIds(snapshot)),
    )
    if (!situation) {
      expect(snapshot.situation).toBeNull()
      return
    }
    expect(situation.detail.league).toBe(league)
    expect(situationDetailSchema.parse(situation.detail)).toEqual(
      situation.detail,
    )
  })
})

describe('a Game as the API sends it', () => {
  const row = {
    id: 'gm_1',
    league: 'nhl' as const,
    sportsDay: '2026-10-17',
    status: 'live',
    startsAt: '2026-10-17T23:00:00Z',
    awayScore: 1,
    homeScore: 2,
    situation: { segmentLabel: 'P2 4:00', detail: { strength: '5 on 4' } },
    awayRank: null,
    homeRank: null,
    awayConference: null,
    homeConference: null,
  }
  const team = (id: string) => ({
    id,
    league: 'nhl' as const,
    name: id,
    abbreviation: id.toUpperCase(),
    logoUrl: null,
  })

  it('tags its Situation, and carries none when there isn’t one', () => {
    const game = toGameSummary(
      row as never,
      team('bos') as never,
      team('tor') as never,
    )
    expect(gameSummarySchema.parse(game)).toEqual(game)
    expect(game.situation?.detail).toEqual({
      league: 'nhl',
      strength: '5 on 4',
    })
    const final = toGameSummary(
      { ...row, situation: null } as never,
      team('bos') as never,
      team('tor') as never,
    )
    expect(final.situation).toBeNull()
  })
})

describe('headlines the web shows', () => {
  const headlines = (league: League) =>
    new Set(
      GAMES.filter(([, l]) => l === league).flatMap(([, , s]) =>
        apiItems(league, s).map((i) => i.headline),
      ),
    )

  it('names the scores as the cards do', () => {
    expect(headlines('nfl')).toContain('Touchdown')
    expect(headlines('mlb')).toContain('Home run')
    expect(headlines('nhl')).toContain('Goal')
    expect(headlines('nba')).toContain('Three-pointer')
  })
})
