/**
 * Who's in the demo (docs/adr/0027): invented teams and players, in real
 * Leagues' shapes. No real team, player or logo is in it.
 */

import type { League } from '@/lib/model/types'

export interface DemoTeam {
  id: string
  league: League
  name: string
  abbreviation: string
}

export interface DemoPlayer {
  id: string
  league: League
  name: string
  teamId: string
  position: string
}

const team = (
  league: League,
  abbreviation: string,
  name: string,
): DemoTeam => ({
  id: `tm_demo_${abbreviation.toLowerCase()}`,
  league,
  name,
  abbreviation,
})

export const TEAMS = {
  HCH: team('nba', 'HCH', 'Harbor City Herons'),
  RMC: team('nba', 'RMC', 'Red Mesa Comets'),
  CBF: team('nba', 'CBF', 'Copper Bay Foxes'),
  NGO: team('nba', 'NGO', 'Northgate Owls'),
  LPL: team('nfl', 'LPL', 'Lakeport Lanterns'),
  GFB: team('nfl', 'GFB', 'Granite Falls Badgers'),
  SPD: team('nfl', 'SPD', 'Silver Plains Drovers'),
  CVG: team('nfl', 'CVG', 'Cape Verity Gulls'),
  KLL: team('nhl', 'KLL', 'Kettle Lake Loons'),
  IHA: team('nhl', 'IHA', 'Iron Harbor Anchors'),
} satisfies Record<string, DemoTeam>

export type TeamKey = keyof typeof TEAMS

const FIRST = (
  'Dario Ellis Theo Jonah Kit Omar Silas Tobin Wes Cal Dex Emmett Finn ' +
  'Hollis Ike Jory Lorne'
).split(' ')
const START =
  'Ash Bram Cott Dun Ever Fenn Glen Hazel Iver Kest Lark Morrow'.split(' ')
const END = 'mere wick stow croft low'.split(' ')

const POSITIONS: Partial<Record<League, Array<string>>> = {
  nba: ['PG', 'SG', 'SF', 'PF', 'C', 'G', 'F'],
  nfl: ['QB', 'RB', 'WR', 'WR', 'TE', 'K'],
  nhl: ['C', 'LW', 'D', 'G'],
}

/** Every Player, a team's in the order of its League's positions. */
export const PLAYERS: ReadonlyArray<DemoPlayer> = Object.values(TEAMS)
  .flatMap((t) =>
    (POSITIONS[t.league] ?? []).map((position) => ({ t, position })),
  )
  .map(({ t, position }, i) => ({
    id: `pl_demo_${i + 1}`,
    league: t.league,
    name: `${FIRST[(i * 5) % FIRST.length]} ${START[i % START.length]}${END[Math.floor(i / START.length) % END.length]}`,
    teamId: t.id,
    position,
  }))

export const playersOf = (key: TeamKey): Array<DemoPlayer> =>
  PLAYERS.filter((p) => p.teamId === TEAMS[key].id)
