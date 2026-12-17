/**
 * The columns a Game summary is built from (toGameSummary in ./rows): every
 * Game column but its box score, which only a Game's detail and a Leg's
 * Progress read. Selecting these instead of the whole row keeps each day,
 * catch-up and Matchup schedule read from loading and decoding every box.
 * Server-only.
 */

import type { GameSummaryRow } from './rows'
import { games } from '@/lib/db/schema'

export const GAME_SUMMARY_COLUMNS = {
  id: games.id,
  league: games.league,
  sportsDay: games.sportsDay,
  startsAt: games.startsAt,
  status: games.status,
  awayScore: games.awayScore,
  homeScore: games.homeScore,
  awayRank: games.awayRank,
  homeRank: games.homeRank,
  awayConference: games.awayConference,
  homeConference: games.homeConference,
  situation: games.situation,
} satisfies { [K in keyof GameSummaryRow]: (typeof games)[K] }
