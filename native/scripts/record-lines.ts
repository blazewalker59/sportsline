/**
 * Recorded Games as the iPhone's line reads them: each item's order, label, score and kind, from the web's own fixtures
 * through its own parsers. `bun native/scripts/record-lines.ts` writes native/tests/fixtures/lines/.
 */
import { writeFileSync } from 'node:fs'
import type { SourceItem } from '@/lib/model/types'
import { parseGame as nba } from '@/lib/sources/nba/parse'
import { parseGame as nfl } from '@/lib/sources/nfl/parse'
import { parseGame as nhl } from '@/lib/sources/nhl/parse'
import { parseFeed as mlb } from '@/lib/sources/mlb/parse'

const root = new URL('../../src/__tests__/fixtures/', import.meta.url).pathname
const read = async (f: string) => await Bun.file(root + f).json()
const games: Record<string, any> = {
  nba: nba(await read('nba/final-401859964.json')),
  cbb: nba(await read('cbb/final-401906774.json'), 'cbb'),
  nfl: nfl(await read('nfl/live-401872964.json'), await read('nfl/live-401872964-plays.json')),
  cfb: nfl(await read('cfb/final-401856704.json'), await read('cfb/final-401856704-plays.json'), 'cfb'),
  nhl: nhl(await read('nhl/pbp-2026020009.json'), await read('nhl/box-2026020009.json')),
  'nhl-live': nhl(await read('nhl/pbp-2026020015.json'), await read('nhl/box-2026020015.json')),
  mlb: mlb(await read('mlb/final-849848.json')),
  'mlb-live': mlb(await read('mlb/live-849844.json')),
}
for (const [name, g] of Object.entries(games)) {
  const items = [...(g.items as Array<SourceItem>)].sort((a, b) => a.sequence - b.sequence)
  writeFileSync(
    new URL(`../tests/fixtures/lines/${name}.json`, import.meta.url).pathname,
    JSON.stringify({
      league: g.league, status: g.status, away: g.away.abbreviation, home: g.home.abbreviation,
      score: [g.score.away, g.score.home], now: g.situation?.segmentLabel ?? null,
      items: items.map((i: any) => [i.kind === 'milestone' ? i.milestone : 'play', i.segmentLabel, i.score.away, i.score.home, i.sequence, i.side ?? null]),
    }) + '\n',
  )
  console.log(name, g.status, g.score, g.situation?.segmentLabel, items.length)
}
