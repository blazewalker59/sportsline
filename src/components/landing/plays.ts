/**
 * The Landing hero's key plays: illustrative, written for the demo, with
 * real Teams and no real players or quotes. Each is a Play as the
 * Timeline draws it (its League, both Teams, the score before and after,
 * the label it headlines with), plus what the hero needs to stage it:
 * how hard it lands, and what it did to the acting Team's win chance and
 * to a Viewer's Stakes.
 *
 * Ordered for rhythm: two plays, then a big one (boom, boom, BOOM).
 */

import type { League } from '@/lib/model/types'

export interface DemoTeam {
  abbr: string
  name: string
  /** Primary color, from lib/brand/teamColors (team color is data). */
  color: string
}

export type Tier = 1 | 2 | 3

export interface DemoPlay {
  id: string
  league: League
  away: DemoTeam
  home: DemoTeam
  /** Which Team made the Play. */
  side: 'away' | 'home'
  /** Scoring bubbles are ink-inverted; Notable ones wear the team's wash. */
  kind: 'scoring' | 'notable'
  /** The headline word, as the feed sets it. */
  label: string
  text: string
  segment: string
  before: readonly [away: number, home: number]
  after: readonly [away: number, home: number]
  /** 1 lands, 2 lands hard, 3 is a game-turner and shakes the floor. */
  tier: Tier
  /** The acting Team's win chance before and after, in percent. */
  win: readonly [before: number, after: number]
  /** What it did to a Viewer's Stakes. */
  stake?: { kind: 'prediction' | 'fantasy'; text: string }
}

const t = (abbr: string, name: string, color: string): DemoTeam => ({
  abbr,
  name,
  color,
})

const NYK = t('NY', 'Knicks', '#1d428a')
const BOS = t('BOS', 'Celtics', '#008348')
const VAN = t('VAN', 'Canucks', '#003e7e')
const EDM = t('EDM', 'Oilers', '#ff4c00')
const SD = t('SD', 'Padres', '#2f241d')
const LAD = t('LAD', 'Dodgers', '#005a9c')
const KC = t('KC', 'Chiefs', '#e31837')
const DEN = t('DEN', 'Broncos', '#fc4c02')
const NYY = t('NYY', 'Yankees', '#132448')
const HOU = t('HOU', 'Astros', '#002d62')
const CHI = t('CHI', 'Bears', '#0b1c3a')
const GB = t('GB', 'Packers', '#204e32')
const DUKE = t('DUKE', 'Blue Devils', '#00539b')
const UNC = t('UNC', 'Tar Heels', '#7bafd4')
const LAL = t('LAL', 'Lakers', '#552583')
const GSW = t('GS', 'Warriors', '#1d428a')
const NYR = t('NYR', 'Rangers', '#0038a8')
const TOR = t('TOR', 'Maple Leafs', '#003e7e')
const TEX = t('TEX', 'Longhorns', '#bf5700')
const MICH = t('MICH', 'Wolverines', '#00274c')

export const PLAYS: ReadonlyArray<DemoPlay> = [
  {
    id: 'bos-and-one',
    league: 'nba',
    away: NYK,
    home: BOS,
    side: 'home',
    kind: 'scoring',
    label: 'Go-ahead',
    text: 'Driving layup through contact, and one. Celtics back in front.',
    segment: 'Q4 2:10',
    before: [98, 97],
    after: [98, 100],
    tier: 1,
    win: [44, 58],
    stake: { kind: 'prediction', text: 'Celtics to win · 54¢ → 61¢' },
  },
  {
    id: 'edm-ppg',
    league: 'nhl',
    away: VAN,
    home: EDM,
    side: 'home',
    kind: 'scoring',
    label: 'Power-play goal',
    text: 'One-timer from the left circle, five-on-four.',
    segment: '3rd 6:41',
    before: [2, 2],
    after: [2, 3],
    tier: 2,
    win: [50, 71],
    stake: { kind: 'fantasy', text: 'Your center · +2.6 pts' },
  },
  {
    id: 'lad-walkoff',
    league: 'mlb',
    away: SD,
    home: LAD,
    side: 'home',
    kind: 'scoring',
    label: 'Walk-off',
    text: 'Two-run homer to left on a 3–1 pitch. Dodgers win.',
    segment: 'Bot 9th',
    before: [3, 3],
    after: [3, 5],
    tier: 3,
    win: [38, 100],
    stake: { kind: 'prediction', text: 'Dodgers to win · settles at $1' },
  },
  {
    id: 'kc-td',
    league: 'nfl',
    away: KC,
    home: DEN,
    side: 'away',
    kind: 'scoring',
    label: 'Touchdown',
    text: 'Fourth-and-goal fade to the back corner.',
    segment: 'Q4 4:55',
    before: [17, 20],
    after: [24, 20],
    tier: 1,
    win: [33, 64],
    stake: { kind: 'fantasy', text: 'Your WR1 · +12.4 pts' },
  },
  {
    id: 'gb-strip',
    league: 'nfl',
    away: CHI,
    home: GB,
    side: 'home',
    kind: 'notable',
    label: 'Strip sack',
    text: 'Blindside hit, ball out, recovered at the Chicago 31.',
    segment: 'Q4 3:02',
    before: [13, 17],
    after: [13, 17],
    tier: 2,
    win: [61, 76],
  },
  {
    id: 'chi-pick6',
    league: 'nfl',
    away: CHI,
    home: GB,
    side: 'away',
    kind: 'scoring',
    label: 'Pick-six',
    text: 'Jumped the out route at the 38 and took it the distance.',
    segment: 'Q4 1:12',
    before: [13, 17],
    after: [20, 17],
    tier: 3,
    win: [22, 79],
    stake: { kind: 'prediction', text: 'Bears +3.5 · now in the money' },
  },
  {
    id: 'nyy-double',
    league: 'mlb',
    away: NYY,
    home: HOU,
    side: 'away',
    kind: 'scoring',
    label: 'RBI double',
    text: 'Line drive into the left-center gap. One run scores.',
    segment: 'Top 6th',
    before: [2, 2],
    after: [3, 2],
    tier: 1,
    win: [48, 59],
  },
  {
    id: 'duke-three',
    league: 'cbb',
    away: DUKE,
    home: UNC,
    side: 'away',
    kind: 'scoring',
    label: 'Go-ahead three',
    text: 'Corner three off the sideline inbounds.',
    segment: '2nd 0:41',
    before: [68, 70],
    after: [71, 70],
    tier: 2,
    win: [41, 67],
    stake: { kind: 'prediction', text: 'Duke to win · 44¢ → 69¢' },
  },
  {
    id: 'gsw-buzzer',
    league: 'nba',
    away: LAL,
    home: GSW,
    side: 'home',
    kind: 'scoring',
    label: 'Buzzer-beater',
    text: 'Pull-up three from the wing as the horn sounds. Warriors win.',
    segment: 'Q4 0:00',
    before: [111, 110],
    after: [111, 113],
    tier: 3,
    win: [31, 100],
    stake: { kind: 'fantasy', text: 'Your guard · +3.0 pts at the horn' },
  },
  {
    id: 'lal-steal',
    league: 'nba',
    away: LAL,
    home: GSW,
    side: 'away',
    kind: 'notable',
    label: 'Steal',
    text: 'Picked off at half court. Lakers ball with 9 seconds left.',
    segment: 'Q4 0:09',
    before: [111, 110],
    after: [111, 110],
    tier: 1,
    win: [55, 68],
  },
  {
    id: 'mich-td',
    league: 'cfb',
    away: TEX,
    home: MICH,
    side: 'home',
    kind: 'scoring',
    label: 'Touchdown',
    text: 'Quarterback keeper off the read option, 11 yards.',
    segment: 'Q4 0:48',
    before: [24, 17],
    after: [24, 24],
    tier: 2,
    win: [18, 46],
  },
  {
    id: 'tor-hat-trick',
    league: 'nhl',
    away: NYR,
    home: TOR,
    side: 'home',
    kind: 'scoring',
    label: 'Hat trick',
    text: 'Third of the night, top shelf from the slot. Hats on the ice.',
    segment: '3rd 9:02',
    before: [2, 3],
    after: [2, 4],
    tier: 3,
    win: [74, 91],
    stake: { kind: 'fantasy', text: 'Your winger · +7.9 pts' },
  },
]

/** The score as the feed's score line reads it. */
export function scoreLine(
  play: DemoPlay,
  score: readonly [number, number],
): string {
  return `${play.away.abbr} ${score[0]} – ${score[1]} ${play.home.abbr}`
}

/** The acting Team. */
export const actor = (play: DemoPlay): DemoTeam =>
  play.side === 'home' ? play.home : play.away
