/**
 * `/api/v1`'s extras (docs/api-v1.md): Sharp picks, a Prediction's odds
 * over its life, the Record for a range, a Fantasy league's race, days,
 * other Matchups, Activity, What-if and History, and Who Has?. Each runs
 * the same read the web's server function runs (src/lib/sharp/queries.ts,
 * src/lib/kalshi/detailRead.ts, src/lib/kalshi/recordSummary.ts,
 * src/lib/fantasy/extrasRead.ts), with the same validation. Joined into
 * v1.ts's routes; answers are in ./schemasExtras.
 *
 * Reads take `read`. Answering Who Has? is the Viewer's own, as a Reaction
 * is: `account`, with an `Idempotency-Key`.
 */

import type { Route } from './v1'
import { UserError } from '@/lib/userError'
import { syncFantasyAs, syncPredictionsAs } from '@/lib/live/refreshNow'
import { pickHistory, slateOn } from '@/lib/sharp/queries'
import { sportsDayOf } from '@/lib/model/sportsDay'
import { ensureDay, ensureDayInput } from '@/lib/timeline/ensureDay'
import {
  predictionDetailInput,
  readPredictionDetail,
} from '@/lib/kalshi/detailRead'
import { kalshiLinks } from '@/lib/kalshi/cashOutRun'
import { predictionIdInput } from '@/lib/kalshi/cashOutQuote'
import {
  readRecordSummary,
  recordSummaryInput,
} from '@/lib/kalshi/recordSummary'
import {
  changeDisplayInput,
  setChangeDisplayAs,
} from '@/lib/kalshi/changeDisplay'
import { bigNightIdInput, dismissBigNight } from '@/lib/fantasy/bigNightRead'
import {
  fantasyLeagueSettingsInput,
  saveFantasyLeagueSettings,
} from '@/lib/fantasy/leagueSettings'
import {
  answerWhoHas,
  leagueIdInput,
  leagueMatchupInput,
  matchupDayInput,
  readLeagueActivity,
  readLeagueHistory,
  readLeagueWhatIf,
  readMatchupDay,
  readMatchupRace,
  readMatchupSchedule,
  readOtherMatchup,
  readWhoHas,
  whoHasAnswerInput,
  whoHasIdInput,
} from '@/lib/fantasy/extrasRead'

import {
  dismissLastNight,
  lastNightInput,
  readLastNight,
} from '@/lib/lastNight/read'

const NO_LEAGUE = 'No such Fantasy league'

const get = (pattern: RegExp, handle: Route['handle']): Route => ({
  method: 'GET',
  pattern,
  scope: 'read',
  handle,
})

/** A league read's answer: a league that isn't the Viewer's is a 404. */
function found<T>(value: T | undefined, message = NO_LEAGUE): T {
  if (value === undefined) throw new UserError(message, 404)
  return value
}

function param(url: URL, name: string): string | undefined {
  return url.searchParams.get(name) ?? undefined
}

/** A whole number from the query or path; anything else is left for zod. */
function num(value: string | undefined): number | undefined {
  if (value === undefined || value.trim() === '') return undefined
  return Number(value)
}

export const EXTRA_ROUTES: ReadonlyArray<Route> = [
  // ─── A past Sports Day no one has opened yet ────────────────────────────
  {
    method: 'POST',
    pattern: /^\/sports-days\/([^/]+)\/ensure$/,
    scope: 'account',
    handle: ({ ctx, params: [sportsDay] }) =>
      ensureDay(ctx, ensureDayInput.parse({ sportsDay })),
  },

  // ─── Sharp picks (docs/adr/0006) ────────────────────────────────────────
  get(/^\/sharp$/, ({ ctx }) => slateOn(ctx.db, sportsDayOf(new Date()))),
  get(/^\/sharp\/history$/, ({ ctx }) => pickHistory(ctx.db)),

  // ─── Predictions: one's odds, and the Record for a range ────────────────
  get(/^\/predictions\/record\/summary$/, ({ ctx, url }) =>
    readRecordSummary(
      ctx,
      recordSummaryInput.parse({
        range: param(url, 'range'),
        from: param(url, 'from'),
        to: param(url, 'to'),
        tz: param(url, 'tz'),
      }),
    ),
  ),
  // Its pages on Kalshi: apart from its detail, as the first ask for an
  // event reads its series from Kalshi.
  get(/^\/predictions\/([^/]+)\/links$/, async ({ ctx, params: [id] }) =>
    found(
      (await kalshiLinks(
        ctx.env,
        ctx.viewer.id,
        predictionIdInput.parse(id),
      )) ?? undefined,
      'No such Prediction',
    ),
  ),
  // `/predictions/record` is v1.ts's own.
  get(/^\/predictions\/(?!record$)([^/]+)$/, async ({ ctx, url, params }) => {
    const detail = await readPredictionDetail(
      ctx,
      predictionDetailInput.parse({
        id: params[0],
        window: param(url, 'window'),
      }),
    )
    if (!detail) throw new UserError('No such Prediction', 404)
    return detail
  }),

  // ─── Last night (src/lib/lastNight) ─────────────────────────────────────
  get(/^\/last-night$/, ({ ctx }) => readLastNight(ctx)),
  {
    method: 'POST',
    pattern: /^\/last-night\/dismiss$/,
    scope: 'account',
    handle: ({ ctx, body }) =>
      dismissLastNight(ctx, lastNightInput.parse(body)),
  },

  // ─── Fantasy extras ─────────────────────────────────────────────────────
  get(/^\/fantasy\/([^/]+)\/race$/, async ({ ctx, params: [id] }) =>
    found(await readMatchupRace(ctx, leagueIdInput.parse(id))),
  ),
  get(/^\/fantasy\/([^/]+)\/day$/, async ({ ctx, url, params: [id] }) =>
    found(
      await readMatchupDay(
        ctx,
        leagueIdInput.parse(id),
        matchupDayInput.parse({
          scoringPeriod: num(param(url, 'scoringPeriod')),
          teamId: num(param(url, 'teamId')),
        }),
      ),
    ),
  ),
  get(/^\/fantasy\/([^/]+)\/schedule$/, async ({ ctx, params: [id] }) =>
    found(await readMatchupSchedule(ctx, leagueIdInput.parse(id))),
  ),
  get(
    /^\/fantasy\/([^/]+)\/matchups\/([^/]+)$/,
    async ({ ctx, params: [id, teamId] }) => {
      const matchup = found(
        await readOtherMatchup(
          ctx,
          leagueIdInput.parse(id),
          leagueMatchupInput.parse({ teamId: num(teamId) }),
        ),
      )
      if (!matchup) throw new UserError('No such Matchup this week', 404)
      return matchup
    },
  ),
  get(/^\/fantasy\/([^/]+)\/activity$/, async ({ ctx, params: [id] }) =>
    found(
      (await readLeagueActivity(ctx, leagueIdInput.parse(id))) ?? undefined,
    ),
  ),
  get(/^\/fantasy\/([^/]+)\/what-if$/, async ({ ctx, params: [id] }) =>
    found(await readLeagueWhatIf(ctx, leagueIdInput.parse(id))),
  ),
  get(/^\/fantasy\/([^/]+)\/history$/, async ({ ctx, params: [id] }) =>
    found(await readLeagueHistory(ctx, leagueIdInput.parse(id))),
  ),

  // ─── The Viewer's own settings, as the web saves them ───────────────────
  {
    method: 'POST',
    pattern: /^\/predictions\/change-display$/,
    scope: 'account',
    handle: ({ ctx, body }) =>
      setChangeDisplayAs(ctx, changeDisplayInput.parse(body)),
  },
  {
    method: 'POST',
    pattern: /^\/fantasy\/leagues$/,
    scope: 'account',
    handle: ({ ctx, body }) =>
      saveFantasyLeagueSettings(ctx, fantasyLeagueSettingsInput.parse(body)),
  },

  {
    method: 'POST',
    pattern: /^\/fantasy\/big-nights\/([^/]+)\/dismiss$/,
    scope: 'account',
    handle: ({ ctx, params: [id] }) =>
      dismissBigNight(ctx, bigNightIdInput.parse(id)),
  },

  // ─── Who Has? (across the Viewer's leagues) ─────────────────────────────
  get(/^\/who-has$/, ({ ctx }) => readWhoHas(ctx)),
  {
    method: 'POST',
    pattern: /^\/who-has\/([^/]+)\/answer$/,
    scope: 'account',
    handle: async ({ ctx, params: [id], body }) => {
      const answer = await answerWhoHas(
        ctx,
        whoHasIdInput.parse(id),
        whoHasAnswerInput.parse(body),
      )
      if (!answer) throw new UserError('No such Who Has? encounter', 404)
      return answer
    },
  },

  // ─── Read the Viewer's accounts now, as the web's Sync now ─────────────
  {
    method: 'POST',
    pattern: /^\/predictions\/sync$/,
    scope: 'account',
    handle: ({ ctx }) => syncPredictionsAs(ctx),
  },
  {
    method: 'POST',
    pattern: /^\/fantasy\/sync$/,
    scope: 'account',
    handle: ({ ctx }) => syncFantasyAs(ctx),
  },
]
