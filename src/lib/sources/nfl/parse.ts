/**
 * ESPN football (NFL and college) → shared model. Pure: no fetching, no
 * clock.
 *
 * A football Play is a snap, including penalties and team timeouts
 * (CONTEXT.md, "Play"). Quarter and half ends become Game Milestones; TV
 * timeouts, the coin toss and the two-minute warning are dropped as noise.
 * College descriptions are normalized to read like the NFL's
 * (collegeDescription).
 */

import {
  competitorTeam,
  espnHeadshot,
  espnPause,
  homeWinChance,
  mapStatus,
  parseScoreboard as parseEspnScoreboard,
  periodEndMilestone,
  quarterLabel,
  refId,
  teamLogo,
} from '../espn/common'
import { gameMilestones } from '../common'
import type {
  EspnCompetitor,
  EspnLeague,
  EspnScoreboard,
  EspnTeams,
} from '../espn/common'
import type { NflCorePlay, NflCorePlays, NflRoster, NflSummary } from './feed'
import type {
  GameSnapshot,
  InvolvedPlayer,
  ScheduledGame,
  Score,
  Side,
  Significance,
  SourceBox,
  SourceItem,
  SourceMilestone,
  SourcePlay,
  SourceRoster,
  SourceTeam,
} from '@/lib/model/types'
import { FOOTBALL_TEAM_STATS, espnTeamStats } from '@/lib/games/teamStats'
import { sportsDayOf } from '@/lib/model/sportsDay'

export { quarterLabel }

const NOISE_TYPES = new Set([
  'Official Timeout',
  'Coin Toss',
  'Two-minute warning',
])
const SEGMENT_END_TYPES = new Set(['End Period', 'End of Half'])
const GAME_END_TYPES = new Set(['End of Game'])
const NOTABLE_TYPES = new Set([
  'Sack',
  'Pass Interception Return',
  'Interception Return Touchdown',
  'Fumble Recovery (Opponent)',
  'Fumble Return Touchdown',
  'Field Goal Missed',
  'Blocked Field Goal',
  'Blocked Punt',
  'Safety',
])
/** A gain of at least this many yards is Notable. */
const BIG_PLAY_YARDS = 20
const NO_FOURTH_DOWN_ATTEMPT = new Set([
  'Punt',
  'Field Goal Good',
  'Field Goal Missed',
  'Penalty',
  'Timeout',
])

export type FootballLeague = Extract<EspnLeague, 'nfl' | 'cfb'>

/**
 * A college play as the NFL writes one: no clock prefix, formation tags,
 * jersey numbers, holder/snapper credits or trailing clock, and yard lines
 * spaced ("TEXAS33" → "TEXAS 33", a team's 0 → the end zone). A review's
 * restated original play becomes just its outcome.
 */
export function collegeDescription(text: string): string {
  return (
    text
      .replace(
        /\.?\s*The previous play is under (?:automatic )?review[^]*?CALL (UPHELD|OVERTURNED|STANDS|CONFIRMED)[^]*$/i,
        (_, call: string) => `. Call ${call.toLowerCase()}.`,
      )
      .replace(/^\(\d{1,2}:\d{2}\)\s*/, '')
      .replace(
        /^(?:No Huddle-Shotgun|No Huddle|Shotgun|Under Center|Pistol)\s+/i,
        '',
      )
      .replace(/#\d{1,2}\s+/g, '')
      .replace(/\s*\((?:H|LS): [^)]*\)/g, '')
      .replace(/,\s*clock \d{1,2}:\d{2}/g, '')
      // ESPN sometimes repeats the extra point.
      .replace(/( \S+ kick attempt [a-z]+)(?:\1)+/g, '$1')
      .replace(/\bthe ([A-Z][A-Z&]+)00\b/g, 'the end zone')
      .replace(
        /\b([A-Z][A-Z&]+)(\d{2})\b/g,
        (_, t: string, yd: string) => `${t} ${Number(yd)}`,
      )
      .replace(/\s{2,}/g, ' ')
      .trim()
  )
}

/**
 * The summary's drive plays in the core API's shape, for when the core API
 * refuses us: the same Plays, with who was Involved only on the latest (the
 * summary names a play's participants only while it's the latest: LiveGame
 * keeps them from then on). A play's team is the one with the ball at its
 * end, as the core API reports it.
 */
export function drivePlays(summary: NflSummary): NflCorePlays {
  const drives = [
    ...(summary.drives?.previous ?? []),
    ...(summary.drives?.current ? [summary.drives.current] : []),
  ]
  return {
    items: drives.flatMap((d) =>
      (d.plays ?? []).map(({ wallclock: _, ...p }) => ({
        ...p,
        team: p.team ?? p.end?.team,
      })),
    ),
  }
}

export function parseGame(
  summary: NflSummary,
  core: NflCorePlays,
  league: FootballLeague = 'nfl',
): GameSnapshot {
  const team = (c: EspnCompetitor): SourceTeam => competitorTeam(league, c)
  const describe = (text: string) =>
    league === 'cfb' ? collegeDescription(text) : text
  const competition = summary.header.competitions[0]
  const status = mapStatus(competition.status)
  const awayC = competition.competitors.find((c) => c.homeAway === 'away')!
  const homeC = competition.competitors.find((c) => c.homeAway === 'home')!
  const away = team(awayC)
  const home = team(homeC)
  const sideOf = (teamId: string | null): Side | null =>
    teamId === home.sourceId ? 'home' : teamId === away.sourceId ? 'away' : null

  // Names come from the box score; anyone it omits (a penalized lineman) is
  // named by the roster sync instead.
  const names = new Map<string, string>()
  for (const t of summary.boxscore?.players ?? []) {
    for (const cat of t.statistics ?? []) {
      for (const a of cat.athletes ?? []) {
        if (a.athlete.displayName)
          names.set(a.athlete.id, a.athlete.displayName)
      }
    }
  }

  // Drive context and wall-clock times live on the summary's drives.
  const drives = [
    ...(summary.drives?.previous ?? []),
    ...(summary.drives?.current ? [summary.drives.current] : []),
  ]
  const playDrive = new Map<
    string,
    { number: number; description: string | null; result: string | null }
  >()
  const wallclock = new Map<string, string>()
  drives.forEach((d, i) => {
    for (const p of d.plays ?? []) {
      playDrive.set(p.id, {
        number: i + 1,
        description: d.description ?? null,
        result: d.displayResult ?? null,
      })
      if (p.wallclock) wallclock.set(p.id, p.wallclock)
    }
  })

  const rows = [...(core.items ?? [])].sort(
    (a, b) => Number(a.sequenceNumber) - Number(b.sequenceNumber),
  )
  const plays: Array<SourcePlay> = []
  const milestones: Array<SourceMilestone> = []
  let previous: Score = { away: 0, home: 0 }
  let sawGameEnd = false

  for (const row of rows) {
    const type = row.type?.text ?? ''
    if (NOISE_TYPES.has(type)) continue
    const sequence = Number(row.sequenceNumber ?? 0)
    const period = row.period?.number ?? 1
    const reported = {
      away: row.awayScore ?? previous.away,
      home: row.homeScore ?? previous.home,
    }
    const rose = reported.away > previous.away || reported.home > previous.home
    // ESPN's own flag decides Scoring, and only a Scoring play moves the
    // score: other rows' scores are unreliable mid-game (a punt reading
    // 0–10 before the touchdown; a penalty on a two-point try dipping back
    // below the touchdown's score). A two-point conversion is credited when
    // ESPN updates its touchdown's row, so the points revise the touchdown
    // instead of landing on the next play.
    const score = row.scoringPlay === false ? previous : reported
    const occurredAt = wallclock.get(row.id) ?? row.modified ?? competition.date

    if (SEGMENT_END_TYPES.has(type) || GAME_END_TYPES.has(type)) {
      const final = GAME_END_TYPES.has(type)
      sawGameEnd ||= final
      milestones.push(
        periodEndMilestone(
          { away, home },
          {
            period,
            final,
            halftime: type === 'End of Half',
            sequence,
            occurredAt,
            score,
          },
        ),
      )
      continue
    }

    const involved = new Map<string, InvolvedPlayer>()
    for (const p of [...(row.participants ?? [])].sort(
      (a, b) => (a.order ?? 0) - (b.order ?? 0),
    )) {
      // The core API refers to an athlete; the summary names them inline.
      const id = refId(p.athlete?.$ref, 'athletes') ?? p.athlete?.id
      if (!id || involved.has(id)) continue
      involved.set(id, {
        sourceId: id,
        name: names.get(id) ?? p.athlete?.displayName ?? `#${id}`,
        role: p.type ?? 'player',
      })
    }

    const scored = row.scoringPlay ?? rose
    previous = score
    const drive = playDrive.get(row.id) ?? null
    plays.push({
      kind: 'play',
      key: `play:${row.id}`,
      sequence,
      occurredAt,
      segmentLabel:
        `${quarterLabel(period)} ${row.clock?.displayValue ?? ''}`.trim(),
      score,
      description: describe((row.text ?? type).trim()),
      playType: type,
      significance: scored ? 'scoring' : significance(row, type),
      side: sideOf(refId(row.team?.$ref, 'teams') ?? row.team?.id ?? null),
      involved: [...involved.values()],
      credits: [],
      detail: {
        type,
        yards: row.statYardage ?? null,
        before: row.start?.downDistanceText ?? null,
        after: row.end?.downDistanceText ?? null,
        down: row.start?.down ?? null,
        distance: row.start?.distance ?? null,
        isPenalty: row.isPenalty ?? false,
        isTurnover: row.isTurnover ?? false,
        drive,
      },
    })
  }

  const finalScore = {
    away: Number(awayC.score ?? previous.away),
    home: Number(homeC.score ?? previous.home),
  }
  milestones.push(
    ...gameMilestones(
      { away, home },
      {
        status,
        plays,
        startsAt: competition.date,
        score: finalScore,
        start: { segmentLabel: 'Q1', verb: 'Kickoff' },
        finalLabel: sawGameEnd ? null : 'Final',
      },
    ),
  )

  const items: Array<SourceItem> = [...plays, ...milestones]
  const lastPlay = rows
    .filter((r) => !NOISE_TYPES.has(r.type?.text ?? ''))
    .at(-1)
  const possession =
    refId(lastPlay?.end?.team?.$ref, 'teams') ?? lastPlay?.end?.team?.id ?? null
  const period = competition.status.period ?? 1
  const live = status === 'live' || status === 'delayed'

  return {
    league,
    sourceGameId: summary.header.id,
    status,
    startsAt: competition.date,
    sportsDay: sportsDayOf(new Date(competition.date)),
    away,
    home,
    score: finalScore,
    situation: live
      ? {
          segmentLabel:
            competition.status.type?.name === 'STATUS_HALFTIME'
              ? 'Halftime'
              : `${quarterLabel(period)} ${competition.status.displayClock ?? ''}`.trim(),
          detail: {
            downDistance: lastPlay?.end?.downDistanceText ?? null,
            possession:
              possession === home.sourceId
                ? home.abbreviation
                : possession === away.sourceId
                  ? away.abbreviation
                  : null,
          },
        }
      : null,
    items,
    box: box(summary, awayC, homeC),
    pause: espnPause(competition.status),
    ...homeWinChance(summary.winprobability, status === 'live'),
  }
}

function significance(row: NflCorePlay, type: string): Significance {
  if (row.isTurnover || NOTABLE_TYPES.has(type)) return 'notable'
  if (row.start?.down === 4 && !NO_FOURTH_DOWN_ATTEMPT.has(type))
    return 'notable'
  if (
    (type === 'Rush' || type === 'Pass Reception') &&
    (row.statYardage ?? 0) >= BIG_PLAY_YARDS
  )
    return 'notable'
  return 'routine'
}

const BOX_CATEGORIES: Array<[string, string]> = [
  ['passing', 'Passing'],
  ['rushing', 'Rushing'],
  ['receiving', 'Receiving'],
  ['defensive', 'Defense'],
]

function box(
  summary: NflSummary,
  awayC: EspnCompetitor,
  homeC: EspnCompetitor,
): SourceBox | null {
  const quarters = Math.max(
    awayC.linescores?.length ?? 0,
    homeC.linescores?.length ?? 0,
  )
  const teams = summary.boxscore?.players ?? []
  if (quarters === 0 && teams.length === 0) return null
  const line = (c: EspnCompetitor) =>
    Array.from({ length: quarters }, (_, i) => {
      const v = c.linescores?.[i]?.displayValue
      return v == null ? null : Number(v)
    })
  const tables: SourceBox['tables'] = []
  for (const [category, title] of BOX_CATEGORIES) {
    for (const [side, c] of [
      ['away', awayC],
      ['home', homeC],
    ] as const) {
      const stats = teams
        .find((t) => t.team.id === c.team.id)
        ?.statistics?.find((s) => s.name === category)
      if (!stats?.athletes?.length) continue
      tables.push({
        side,
        title: `${c.team.abbreviation ?? c.team.id} ${title}`,
        columns: stats.labels ?? [],
        rows: stats.athletes.map((a) => ({
          player: {
            sourceId: a.athlete.id,
            name: a.athlete.displayName ?? `#${a.athlete.id}`,
          },
          note: null,
          sub: false,
          values: a.stats ?? [],
        })),
      })
    }
  }
  return {
    linescore: {
      segments: Array.from({ length: quarters }, (_, i) =>
        i < 4 ? String(i + 1) : quarterLabel(i + 1),
      ),
      away: line(awayC),
      home: line(homeC),
      totalColumns: ['T'],
      awayTotals: [Number(awayC.score ?? 0)],
      homeTotals: [Number(homeC.score ?? 0)],
    },
    tables,
    teamStats: espnTeamStats(
      summary.boxscore?.teams,
      awayC.team.id,
      homeC.team.id,
      FOOTBALL_TEAM_STATS,
    ),
  }
}

export function parseScoreboard(
  scoreboard: EspnScoreboard,
  league: FootballLeague = 'nfl',
): Array<ScheduledGame> {
  return parseEspnScoreboard(scoreboard, league)
}

export function parseRoster(
  teams: EspnTeams,
  rosters: ReadonlyArray<{ teamId: string; roster: NflRoster }>,
  league: FootballLeague = 'nfl',
): SourceRoster {
  const list = teams.sports?.[0]?.leagues?.[0]?.teams ?? []
  return {
    teams: list.map(({ team: t }) => ({
      sourceId: t.id,
      name: t.displayName ?? t.id,
      abbreviation: t.abbreviation ?? t.id,
      logoUrl: teamLogo(league, t.abbreviation ?? t.id, t.id),
    })),
    players: rosters.flatMap(({ teamId, roster }) =>
      (roster.athletes ?? []).flatMap((group) =>
        (group.items ?? []).map((p) => ({
          sourceId: p.id,
          name: p.fullName ?? p.displayName ?? `#${p.id}`,
          teamSourceId: teamId,
          position: p.position?.abbreviation ?? null,
          headshotUrl: espnHeadshot(p.headshot?.href),
        })),
      ),
    ),
  }
}
