/**
 * The `/api/v1` contract as JSON Schema (draft 2020-12), one document per
 * file in api/schema/, for the native client to generate or check its
 * types against (docs/adr/0013). Written by scripts/export-api-schema.ts;
 * a test fails when the committed files fall behind. Pure.
 */

import { z } from 'zod'
import { API_SCHEMAS } from './schemas'
import { API_EXTRA_SCHEMAS } from './schemasExtras'
import { ENTITY_INPUTS, ENTITY_SCHEMAS } from './entityInputs'
import { gamesInput, timelineInput } from '@/lib/timeline/read'
import { timelineChangesInput } from '@/lib/timeline/changes'
import { timelineStakesInput } from '@/lib/timeline/stakesRead'
import { outlookInput } from '@/lib/outlook/read'
import { gameDetailInput } from '@/lib/games/read'
import { gameLinesInput } from '@/lib/games/linesRead'
import {
  followInput,
  leagueSettingsInput,
  priceDisplayInput,
  readMarkerInput,
} from '@/lib/viewer/actions'
import { reactionInput } from '@/lib/reactions/actions'
import { cashOutInput, cashOutQuoteInput } from '@/lib/kalshi/cashOutQuote'
import { moveInput } from '@/lib/fantasy/rosterMoves'
import { lineupChangeInput, lineupInput } from '@/lib/fantasy/lineupChanges'
import { availableViewInput } from '@/lib/fantasy/availableView'
import { predictionDetailInput } from '@/lib/kalshi/detailRead'
import { recordSummaryInput } from '@/lib/kalshi/recordSummary'
import { matchupDayInput, whoHasAnswerInput } from '@/lib/fantasy/extrasRead'
import { changeDisplayInput } from '@/lib/kalshi/changeDisplay'
import { fantasyLeagueSettingsInput } from '@/lib/fantasy/leagueSettings'
import { leagueAddInput } from '@/lib/fantasy/addLeague'
import { espnConnectInput, sleeperConnectInput } from '@/lib/fantasy/connect'
import {
  kalshiKeyFinishInput,
  kalshiSignInFinishInput,
} from '@/lib/kalshi/connect'

/** The handlers' own input schemas, as the routes parse them. */
const API_INPUTS = {
  'timeline.input': timelineInput,
  'timeline-changes.input': timelineChangesInput,
  'timeline-stakes.input': timelineStakesInput,
  'outlook.input': outlookInput,
  'games.input': gamesInput,
  'game-lines.input': gameLinesInput,
  'game-detail.input': gameDetailInput,
  'follow.input': followInput,
  'reaction.input': reactionInput,
  'read-marker.input': readMarkerInput,
  'league-order.input': leagueSettingsInput,
  'price-display.input': priceDisplayInput,
  'cash-out-quote.input': cashOutQuoteInput,
  'cash-out.input': cashOutInput,
  'roster-move.input': moveInput,
  'fantasy-lineup.input': lineupInput,
  'fantasy-lineup-change.input': lineupChangeInput,
  'fantasy-players.input': availableViewInput,
} as const

/** The extras' inputs (./v1Extras.ts), kept apart to keep merges small. */
const API_EXTRA_INPUTS = {
  'prediction-detail.input': predictionDetailInput,
  'prediction-record-summary.input': recordSummaryInput,
  'fantasy-day.input': matchupDayInput,
  'who-has-answer.input': whoHasAnswerInput,
  'change-display.input': changeDisplayInput,
  'fantasy-leagues.input': fantasyLeagueSettingsInput,
  'kalshi-sign-in-finish.input': kalshiSignInFinishInput,
  'kalshi-key-finish.input': kalshiKeyFinishInput,
  'espn-connect.input': espnConnectInput,
  'sleeper-connect.input': sleeperConnectInput,
  'league-add.input': leagueAddInput,
} as const

/** File name (without `.json`) → its contents. */
export function apiJsonSchemas(): Record<string, string> {
  const files: Record<string, string> = {}
  const write = (name: string, schema: z.ZodType, io: 'input' | 'output') => {
    const json = z.toJSONSchema(schema, {
      io,
      unrepresentable: 'throw',
      // Each named type (`.meta({ id })`) sits once under $defs. Answers
      // may gain fields within v1, so a client must ignore ones it doesn't
      // know: the schema doesn't forbid them.
      override: ({ jsonSchema }) => {
        if (io === 'output' && jsonSchema.additionalProperties === false)
          delete jsonSchema.additionalProperties
        // `z.number().int()` is `integer`; zod's safe-integer bounds are
        // noise to a client (an i64 holds them).
        if (
          jsonSchema.type === 'integer' &&
          jsonSchema.minimum === Number.MIN_SAFE_INTEGER &&
          jsonSchema.maximum === Number.MAX_SAFE_INTEGER
        ) {
          delete jsonSchema.minimum
          delete jsonSchema.maximum
        }
      },
    })
    files[name] = `${JSON.stringify({ title: name, ...json }, null, 2)}\n`
  }
  for (const [name, schema] of Object.entries({
    ...API_SCHEMAS,
    ...ENTITY_SCHEMAS,
  }))
    write(name, schema, 'output')
  for (const [name, schema] of Object.entries(API_EXTRA_SCHEMAS))
    write(name, schema, 'output')
  for (const [name, schema] of Object.entries({
    ...API_INPUTS,
    ...ENTITY_INPUTS,
  }))
    write(name, schema, 'input')
  for (const [name, schema] of Object.entries(API_EXTRA_INPUTS))
    write(name, schema, 'input')
  return files
}
