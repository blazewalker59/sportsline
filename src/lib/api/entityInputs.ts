/**
 * The entity screens' part of api/schema/ (./jsonSchema): their answers
 * (./entitySchemas) and the handlers' own input schemas, as the routes
 * (./entityRoutes) parse them. Server-only (the inputs live with their
 * handlers).
 */

import { teamGameInput } from './entityRoutes'
import { playDetailInput } from '@/lib/games/playDetail'
import { lastNightInput } from '@/lib/lastNight/read'
import { playerIdInput, playerPageInput } from '@/lib/players/read'
import { standingsInput } from '@/lib/standings/read'
import { teamIdInput } from '@/lib/teams/read'
import {
  followablesSearchInput,
  leagueFollowablesInput,
} from '@/lib/viewer/followables'
import { alertLevelsInput } from '@/lib/push/levels'
import {
  cardPhoneInput,
  cardRemovedInput,
  cardShowInput,
  cardStartTokenInput,
  cardUpdateTokenInput,
} from '@/lib/liveCard/schema'
import { phoneAlertsInput, phoneTokenInput } from '@/lib/push/phones'

export { ENTITY_SCHEMAS } from './entitySchemas'

export const ENTITY_INPUTS = {
  'play.input': playDetailInput,
  'player.input': playerIdInput,
  'player-plays.input': playerPageInput,
  'standings.input': standingsInput,
  'team.input': teamIdInput,
  'team-game.input': teamGameInput,
  'follows-search.input': followablesSearchInput,
  'follows-teams.input': leagueFollowablesInput,
  'alerts.input': alertLevelsInput,
  'phone-alerts.input': phoneAlertsInput,
  'phone-alerts-on.input': phoneTokenInput,
  'live-activity.input': cardPhoneInput,
  'live-activity-phone.input': cardStartTokenInput,
  'live-activity-show.input': cardShowInput,
  'live-activity-card.input': cardUpdateTokenInput,
  'live-activity-card-remove.input': cardRemovedInput,
  'last-night-dismiss.input': lastNightInput,
} as const
