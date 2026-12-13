/** bun scripts/nba-position-stats.ts > src/lib/players/nbaBenchmarks.json */
const response = await fetch(
  'https://site.web.api.espn.com/apis/common/v3/sports/basketball/nba/statistics/byathlete?region=us&lang=en&contentorigin=espn&limit=600&season=2026&seasontype=2&sort=offensive.avgPoints:desc',
)
if (!response.ok) throw new Error(`ESPN: ${response.status}`)
const data: {
  pagination: { count: number }
  requestedSeason: { displayName: string; type: { name: string } }
  categories: Array<{ name: string; names: Array<string> }>
  athletes: Array<{
    athlete: { position: { abbreviation: string } }
    categories: Array<{ name: string; values: Array<number> }>
  }>
} = await response.json()
if (
  data.pagination.count !== data.athletes.length ||
  data.requestedSeason.type.name !== 'Regular Season'
)
  throw new Error('Expected a complete regular season')

const metrics = {
  'FG%': ['fieldGoalPct', 'fieldGoalsAttempted'],
  '3P%': ['threePointFieldGoalPct', 'threePointFieldGoalsAttempted'],
  'FT%': ['freeThrowPct', 'freeThrowsAttempted'],
  REB: ['avgRebounds'],
  AST: ['avgAssists'],
  BLK: ['avgBlocks'],
  STL: ['avgSteals'],
  PF: ['avgFouls'],
  TO: ['avgTurnovers'],
  PTS: ['avgPoints'],
}
const players = data.athletes.map(({ athlete, categories }) => {
  const stats: Record<string, number> = {}
  for (const category of categories) {
    const names = data.categories.find((c) => c.name === category.name)?.names
    names?.forEach((key, i) => {
      stats[key] = category.values[i]
    })
  }
  return { position: athlete.position.abbreviation.slice(-1), stats }
})
const minGames = 41
const minAttempts = 50
function group(position: string) {
  const peers = players.filter(
    (p) => p.position === position && p.stats.gamesPlayed >= minGames,
  )
  const ranges = Object.fromEntries(
    Object.entries(metrics).map(([label, [key, attempts]]) => {
      const values = peers
        .filter((p) => !attempts || p.stats[attempts] >= minAttempts)
        .map((p) => p.stats[key])
        .filter(Number.isFinite)
        .sort((a, b) => a - b)
      if (values.length < 15)
        throw new Error(`Insufficient data: ${position} ${label}`)
      return [
        label,
        [1 / 3, 0.5, 2 / 3].map((q) =>
          Number(values[Math.ceil(q * values.length) - 1].toFixed(1)),
        ),
      ]
    }),
  )
  return { count: peers.length, ranges }
}
console.log(
  JSON.stringify({
    season: data.requestedSeason.displayName,
    minGames,
    minAttempts,
    guards: group('G'),
    forwards: group('F'),
    centers: group('C'),
  }),
)
export {}
