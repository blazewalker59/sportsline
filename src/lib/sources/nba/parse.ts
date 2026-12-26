/**
 * ESPN NBA → shared model. Pure: no fetching, no clock.
 *
 * An NBA Play is a single game event: a shot or free throw, rebound, foul,
 * turnover, steal, block, substitution, timeout, jump ball or review
 * (CONTEXT.md, "Play"). Quarter ends become Game Milestones.
 *
 * ESPN names participants without roles, so each player's role comes from
 * how the sentence names them ("X makes … (Y assists)", "X blocks …",
 * "A enters the game for B").
 */

import {
  HALVES,
  QUARTERS,
  competitorTeam,
  espnHeadshot,
  espnPause,
  homeWinChance,
  mapStatus,
  periodEndMilestone,
  teamLogo,
} from '../espn/common'
import { gameMilestones, takesLead } from '../common'
import type { NbaRoster, NbaSummary } from './feed'
import type { EspnLeague, EspnTeams, PeriodFormat } from '../espn/common'
import type { BasketballStats } from '@/lib/fantasy/basketballMilestones'
import type {
  GameSnapshot,
  InvolvedPlayer,
  Score,
  Side,
  Significance,
  SourceBox,
  SourceItem,
  SourceMilestone,
  SourcePlay,
  SourceRoster,
} from '@/lib/model/types'
import { BASKETBALL_TEAM_STATS, espnTeamStats } from '@/lib/games/teamStats'
import {
  BASKETBALL_MILESTONE_CREDIT,
  basketballMilestones,
  emptyBasketballStats,
} from '@/lib/fantasy/basketballMilestones'
import { sportsDayOf } from '@/lib/model/sportsDay'

type BasketballLeague = Extract<EspnLeague, 'nba' | 'cbb'>

/** Momentum and officiating moments worth surfacing even when nothing scores. */
const NOTABLE =
  /block|steal|flagrant|technical|ejection|challenge|review|goaltending|jumpball|jump ball/i

const BOX_COLUMNS = [
  'MIN',
  'PTS',
  'REB',
  'AST',
  'FG',
  '3PT',
  'FT',
  'STL',
  'BLK',
  'TO',
  '+/-',
]

function escape(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

/** What the sentence says each named player did. */
export function roleOf(
  text: string,
  name: string,
  index: number,
  shooting: boolean,
): string {
  const n = escape(name)
  if (new RegExp(`\\(${n} assists\\)`).test(text)) return 'assist'
  if (new RegExp(`\\(${n} steals\\)`).test(text)) return 'steal'
  if (new RegExp(`^${n} blocks\\b`).test(text)) return 'blocker'
  if (new RegExp(`^${n} (?:offensive |defensive )?rebound\\b`, 'i').test(text))
    return 'rebounder'
  if (new RegExp(`enters the game for ${n}\\b`).test(text)) return 'sub out'
  if (new RegExp(`^${n} enters the game`).test(text)) return 'sub in'
  if (new RegExp(`blocks ${n}\\b`).test(text)) return 'shooter'
  if (index === 0) return shooting ? 'shooter' : 'player'
  return 'player'
}

/**
 * A Game's snapshot from ESPN's summary. College basketball (`league`) reads
 * the same shapes, with halves for quarters and its own logos and ranks.
 */
export function parseGame(
  summary: NbaSummary,
  league: BasketballLeague = 'nba',
): GameSnapshot {
  const format = league === 'cbb' ? HALVES : QUARTERS
  const competition = summary.header.competitions[0]
  const status = mapStatus(competition.status)
  const awayC = competition.competitors.find((c) => c.homeAway === 'away')!
  const homeC = competition.competitors.find((c) => c.homeAway === 'home')!
  const away = competitorTeam(league, awayC)
  const home = competitorTeam(league, homeC)
  const sideOf = (teamId: string | undefined): Side | null =>
    teamId === home.sourceId ? 'home' : teamId === away.sourceId ? 'away' : null

  const names = new Map<string, string>()
  for (const t of summary.boxscore?.players ?? []) {
    for (const cat of t.statistics ?? []) {
      for (const a of cat.athletes ?? []) {
        if (a.athlete.displayName)
          names.set(a.athlete.id, a.athlete.displayName)
      }
    }
  }

  const rows = [...(summary.plays ?? [])].sort(
    (a, b) => Number(a.sequenceNumber) - Number(b.sequenceNumber),
  )
  const plays: Array<SourcePlay> = []
  const milestones: Array<SourceMilestone> = []
  const playerStats = new Map<string, BasketballStats>()
  let previous: Score = { away: 0, home: 0 }
  let sawGameEnd = false

  for (const row of rows) {
    const type = row.type?.text ?? ''
    const sequence = Number(row.sequenceNumber ?? 0)
    const period = row.period?.number ?? 1
    const score = {
      away: row.awayScore ?? previous.away,
      home: row.homeScore ?? previous.home,
    }
    const occurredAt = row.wallclock ?? competition.date

    if (type === 'End Period' || type === 'End Game') {
      const final = type === 'End Game'
      sawGameEnd ||= final
      milestones.push(
        periodEndMilestone(
          { away, home },
          {
            period,
            final,
            halftime: period === format.halftimeAfter,
            sequence,
            occurredAt,
            score,
          },
          format,
        ),
      )
      previous = score
      continue
    }

    const text = (row.text ?? type).trim()
    const involved: Array<InvolvedPlayer> = []
    ;(row.participants ?? []).forEach((p, i) => {
      const id = p.athlete?.id
      if (!id || involved.some((x) => x.sourceId === id)) return
      const name = names.get(id) ?? `#${id}`
      involved.push({
        sourceId: id,
        name,
        role: roleOf(text, name, i, Boolean(row.shootingPlay)),
      })
    })

    const credits: SourcePlay['credits'] = []
    for (const player of involved) {
      const before = playerStats.get(player.sourceId) ?? emptyBasketballStats()
      const after = { ...before }
      if (player.role === 'shooter') after.points += row.scoreValue ?? 0
      if (player.role === 'rebounder') after.rebounds++
      if (player.role === 'assist') after.assists++
      if (player.role === 'steal') after.steals++
      if (player.role === 'blocker') after.blocks++
      for (const milestone of basketballMilestones(before, after)) {
        credits.push({
          sourceId: player.sourceId,
          name: player.name,
          credit: BASKETBALL_MILESTONE_CREDIT + milestone,
        })
      }
      playerStats.set(player.sourceId, after)
    }

    const scored = score.away > previous.away || score.home > previous.home
    // Baskets come ~100 a game, so in the NBA only a go-ahead one (giving a
    // team the lead, from behind or from a tie) is Scoring (CONTEXT.md).
    const goAhead = scored && takesLead(previous, score)
    previous = score
    plays.push({
      kind: 'play',
      key: `play:${row.id}`,
      sequence,
      occurredAt,
      segmentLabel:
        `${format.label(period)} ${row.clock?.displayValue ?? ''}`.trim(),
      score,
      description: text,
      playType: type,
      significance: significance(goAhead, type, text),
      side: sideOf(row.team?.id),
      involved,
      credits,
      detail: {
        type,
        points: row.scoreValue ?? 0,
        shot: Boolean(row.shootingPlay),
        x: row.coordinate?.x ?? null,
        y: row.coordinate?.y ?? null,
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
        start: { segmentLabel: format.label(1), verb: 'Tip-off' },
        finalLabel: sawGameEnd ? null : 'Final',
      },
    ),
  )

  const items: Array<SourceItem> = [...plays, ...milestones]
  const live = status === 'live' || status === 'delayed'
  const period = competition.status.period ?? 1
  const halftime = competition.status.type?.name === 'STATUS_HALFTIME'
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
          segmentLabel: halftime
            ? 'Halftime'
            : `${format.label(period)} ${competition.status.displayClock ?? ''}`.trim(),
          detail: halftime ? {} : { onCourt: onCourt(summary) },
        }
      : null,
    items,
    box: box(summary, awayC, homeC, format),
    pause: espnPause(competition.status),
    ...homeWinChance(summary.winprobability, status === 'live'),
  }
}

function significance(
  goAhead: boolean,
  type: string,
  text: string,
): Significance {
  if (goAhead) return 'scoring'
  if (NOTABLE.test(type) || NOTABLE.test(text)) return 'notable'
  return 'routine'
}

/**
 * The Players on the court, by Source id: ESPN marks each team's five
 * `active`. A team with more marked (a glitch) is left out.
 */
export function onCourt(summary: NbaSummary): Array<string> {
  return (summary.boxscore?.players ?? []).flatMap((t) => {
    const active = (t.statistics?.[0]?.athletes ?? []).filter(
      (a) => a.active && !a.didNotPlay,
    )
    return active.length <= 5 ? active.map((a) => a.athlete.id) : []
  })
}

function box(
  summary: NbaSummary,
  awayC: NbaSummary['header']['competitions'][0]['competitors'][0],
  homeC: typeof awayC,
  format: PeriodFormat,
): SourceBox | null {
  const quarters = Math.max(
    awayC.linescores?.length ?? 0,
    homeC.linescores?.length ?? 0,
  )
  const teams = summary.boxscore?.players ?? []
  if (quarters === 0 && teams.length === 0) return null
  const line = (c: typeof awayC) =>
    Array.from({ length: quarters }, (_, i) => {
      const v = c.linescores?.[i]?.displayValue
      return v == null ? null : Number(v)
    })
  const tables: SourceBox['tables'] = []
  for (const [side, c] of [
    ['away', awayC],
    ['home', homeC],
  ] as const) {
    const stats = teams.find((t) => t.team.id === c.team.id)?.statistics?.[0]
    if (!stats?.athletes?.length) continue
    const index = (name: string) => stats.names?.indexOf(name) ?? -1
    const columns = BOX_COLUMNS.filter((name) => index(name) >= 0)
    tables.push({
      side,
      title: `${c.team.abbreviation ?? c.team.id} Players`,
      columns,
      rows: stats.athletes
        .filter((a) => !a.didNotPlay)
        .map((a) => ({
          player: {
            sourceId: a.athlete.id,
            name: a.athlete.displayName ?? `#${a.athlete.id}`,
          },
          note: a.athlete.position?.abbreviation ?? null,
          sub: !a.starter,
          values: columns.map((name) => a.stats?.[index(name)] ?? ''),
        })),
    })
  }
  return {
    linescore: {
      segments: Array.from({ length: quarters }, (_, i) =>
        i < format.regulation ? String(i + 1) : format.label(i + 1),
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
      BASKETBALL_TEAM_STATS,
    ),
  }
}

export function parseRoster(
  teams: EspnTeams,
  rosters: ReadonlyArray<{ teamId: string; roster: NbaRoster }>,
): SourceRoster {
  const list = teams.sports?.[0]?.leagues?.[0]?.teams ?? []
  return {
    teams: list.map(({ team: t }) => ({
      sourceId: t.id,
      name: t.displayName ?? t.id,
      abbreviation: t.abbreviation ?? t.id,
      logoUrl: teamLogo('nba', t.abbreviation ?? t.id, t.id),
    })),
    players: rosters.flatMap(({ teamId, roster }) =>
      (roster.athletes ?? []).map((p) => ({
        sourceId: p.id,
        name: p.fullName ?? p.displayName ?? `#${p.id}`,
        teamSourceId: teamId,
        position: p.position?.abbreviation ?? null,
        headshotUrl: espnHeadshot(p.headshot?.href),
      })),
    ),
  }
}
