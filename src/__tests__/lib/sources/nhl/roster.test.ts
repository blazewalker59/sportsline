import { afterEach, describe, expect, it, vi } from 'vitest'
import uta from '../../../fixtures/nhl/roster-UTA-20262027.json'
import type { NhlClubRoster } from '@/lib/sources/nhl/feed'
import { nhlAdapter, nhlSeasons } from '@/lib/sources/nhl'
import { parseRoster } from '@/lib/sources/nhl/parse'

const teams = {
  data: [
    { id: 10, fullName: 'Toronto Maple Leafs', triCode: 'TOR' },
    // Utah's code twice: the current club has the higher id.
    { id: 59, fullName: 'Utah Hockey Club', triCode: 'UTA' },
    { id: 68, fullName: 'Utah Mammoth', triCode: 'UTA' },
    // A retired franchise, not in the standings.
    { id: 32, fullName: 'Quebec Nordiques', triCode: 'QUE' },
  ],
}
const standings = {
  standings: [
    { teamAbbrev: { default: 'TOR' } },
    { teamAbbrev: { default: 'UTA' } },
  ],
}

describe('NHL parseRoster (club rosters)', () => {
  // Recorded from api-web.nhle.com/v1/roster/UTA/current (2026-12-19),
  // trimmed to three of each group.
  const roster = parseRoster(
    teams,
    standings,
    new Map([['UTA', uta as NhlClubRoster]]),
  )

  it('lists the current clubs once each', () => {
    expect(roster.teams.map((t) => [t.sourceId, t.abbreviation])).toEqual([
      ['10', 'TOR'],
      ['68', 'UTA'],
    ])
  })

  it("maps every group's players onto their club, with NHL.com's headshots", () => {
    expect(roster.players).toHaveLength(
      uta.forwards.length + uta.defensemen.length + uta.goalies.length,
    )
    expect(roster.players[0]).toEqual({
      sourceId: '8485594',
      name: 'Yegor Borikov',
      teamSourceId: '68',
      position: 'R',
      headshotUrl: 'https://assets.nhle.com/mugs/nhl/20262027/UTA/8485594.png',
    })
    const goalie = roster.players.find(
      (p) => p.sourceId === String(uta.goalies[0].id),
    )
    expect(goalie?.position).toBe('G')
    expect(new Set(roster.players.map((p) => p.teamSourceId))).toEqual(
      new Set(['68']),
    )
  })

  it('leaves out the players of a club whose roster is missing', () => {
    expect(roster.players.some((p) => p.teamSourceId === '10')).toBe(false)
  })

  it('lists a player traded mid-sync once, on the last club read', () => {
    const p = { id: 1, firstName: { default: 'A' }, lastName: { default: 'B' } }
    const both = parseRoster(
      teams,
      standings,
      new Map<string, NhlClubRoster>([
        ['TOR', { forwards: [{ ...p, positionCode: 'C' }] }],
        ['UTA', { forwards: [{ ...p, positionCode: 'C' }] }],
      ]),
    )
    expect(both.players).toEqual([
      expect.objectContaining({ sourceId: '1', teamSourceId: '68' }),
    ])
  })
})

describe('nhlAdapter.roster', () => {
  afterEach(() => vi.unstubAllGlobals())

  function stub(failing: ReadonlySet<string>) {
    const urls: Array<string> = []
    vi.stubGlobal('fetch', (input: string) => {
      urls.push(input)
      const json = (body: unknown, status = 200) =>
        Promise.resolve(new Response(JSON.stringify(body), { status }))
      if (input.endsWith('/stats/rest/en/team')) return json(teams)
      if (input.endsWith('/standings/now')) return json(standings)
      const club = /\/roster\/([A-Z]+)\/current$/.exec(input)?.[1]
      if (club && failing.has(club)) return json({ message: 'nope' }, 404)
      if (club) return json(uta)
      return json({}, 404)
    })
    return urls
  }

  it('reads each current club’s roster, never the retired stats bios', async () => {
    const urls = stub(new Set())
    const roster = await nhlAdapter.roster(2026)
    expect(urls.filter((u) => u.includes('/roster/')).sort()).toEqual([
      'https://api-web.nhle.com/v1/roster/TOR/current',
      'https://api-web.nhle.com/v1/roster/UTA/current',
    ])
    expect(urls.some((u) => u.includes('/bios'))).toBe(false)
    expect(roster.teams).toHaveLength(2)
  })

  it('fails the sync when more than a quarter of clubs fail', async () => {
    stub(new Set(['TOR']))
    vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    await expect(nhlAdapter.roster(2026)).rejects.toThrow(
      'NHL club rosters unavailable for 1 of 2 clubs',
    )
  })
})

describe('nhlSeasons', () => {
  it("rolls over with September's preseason", () => {
    expect(nhlSeasons(new Date('2026-10-02T12:00:00Z'))).toEqual([
      '20262027',
      '20252026',
    ])
    expect(nhlSeasons(new Date('2026-09-20T12:00:00Z'))[0]).toBe('20262027')
  })
})
