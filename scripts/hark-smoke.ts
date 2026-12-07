/**
 * A manual smoke test of the Live Activity against the real Hark API
 * (docs/adr/0014): starts a demo game card on your iPhone (this alerts it,
 * and takes the phone's one Live Activity slot), updates it a few times,
 * then ends it on a Final. Run it yourself; nothing runs it automatically.
 *
 *   HARK_WEBHOOK_URL=https://hark.fyi/hooks/whk_… bun scripts/hark-smoke.ts
 *   bun scripts/hark-smoke.ts --step-seconds 15 --hold-seconds 30 --style ring
 *
 * Right after a push-to-start the iPhone hasn't registered the card's
 * update token, and Hark delivers updates sent then to no device
 * (`accepted: 0`). So the first update waits `--hold-seconds` (25), the
 * rest come `--step-seconds` (10) apart, each line shows `accepted`, and
 * an undelivered one is retried (as a new request) up to 3 times.
 *
 * Without HARK_WEBHOOK_URL in the environment it reads .dev.vars. The
 * webhook is never printed. Uses the app's own client and card formatting
 * (src/lib/liveActivity), so what you see is what Sportsline sends. Six
 * requests in all (more with retries), far under Hark's 300 a minute.
 */

import { readFileSync } from 'node:fs'
import { gameCard } from '../src/lib/liveActivity/format'
import { harkClient, isWebhookUrl, redact } from '../src/lib/liveActivity/hark'
import type { GameFacts } from '../src/lib/liveActivity/format'
import type { HarkResult, HarkStyle } from '../src/lib/liveActivity/hark'

function arg(name: string): string | undefined {
  const i = process.argv.indexOf(`--${name}`)
  return i >= 0 ? process.argv[i + 1] : undefined
}

function webhook(): string {
  let url = process.env.HARK_WEBHOOK_URL?.trim()
  if (!url) {
    try {
      const vars = readFileSync('.dev.vars', 'utf8')
      url = /^HARK_WEBHOOK_URL\s*=\s*"?([^"\n]+)"?/m.exec(vars)?.[1]?.trim()
    } catch {
      // No .dev.vars: reported below.
    }
  }
  if (!url || !isWebhookUrl(url)) {
    console.error(
      'Set HARK_WEBHOOK_URL (https://hark.fyi/hooks/whk_…) in the environment or .dev.vars.',
    )
    process.exit(2)
  }
  return url
}

const stepMs = Number(arg('step-seconds') ?? 10) * 1000
const holdMs = Number(arg('hold-seconds') ?? 25) * 1000
const RETRIES = 3
const style = (arg('style') ?? 'hero') as HarkStyle
const client = harkClient(webhook())
const run = `smoke-${Date.now()}`
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))

function show(what: string, r: HarkResult): void {
  const accepted = r.ok ? r.accepted : null
  const mark = !r.ok
    ? 'REFUSED'
    : accepted === 0
      ? 'NOT DELIVERED'
      : 'delivered'
  console.log(
    `${what}: ${mark} (accepted ${accepted ?? '?'})`,
    redact(JSON.stringify(r)),
  )
  if (!r.ok) {
    console.error('Hark refused it; stopping.')
    process.exit(1)
  }
}

/** Send, retrying `accepted: 0` with a fresh Idempotency-Key. */
async function delivered(
  what: string,
  send: (idempotencyKey: string) => Promise<HarkResult>,
): Promise<void> {
  for (let attempt = 0; attempt <= RETRIES; attempt++) {
    const label = attempt === 0 ? what : `${what} (retry ${attempt})`
    const r = await send(`${run}-${what}-${attempt}`)
    show(label, r)
    if (!r.ok || r.accepted !== 0) return
    if (attempt < RETRIES) await sleep(10_000)
  }
  console.warn(`${what}: never delivered; iOS may have dropped the start.`)
}

const base: GameFacts = {
  id: 'smoke',
  league: 'nfl',
  status: 'live',
  score: { away: 20, home: 17 },
  segmentLabel: 'Q4 6:12',
  away: {
    abbreviation: 'KC',
    colors: { primary: '#e31837', secondary: '#ffb81c' },
  },
  home: {
    abbreviation: 'DEN',
    colors: { primary: '#fb4f14', secondary: '#002244' },
  },
  situationLine: '2nd & 7 at DEN 41',
}
const stakes = {
  predictions: [{ title: 'Chiefs to win', chance: 0.64 }],
  starters: [],
}
const card = (
  facts: Partial<GameFacts>,
  play: Parameters<typeof gameCard>[2] = null,
) => gameCard({ ...base, ...facts }, stakes, play, style, Date.now())

console.log('Starting a demo Live Activity (your iPhone will be alerted)…')
const first = card({})
const started = await client.start(
  {
    ...first.content,
    key: 'sportsline-smoke',
    replace: true,
    expiresInSeconds: 900,
    staleAfterSeconds: 300,
  },
  `${run}-start`,
)
show('start', started)
const id = (started.ok && started.activityId) || 'sportsline-smoke'
console.log(`Waiting ${holdMs / 1000}s for the iPhone to register for updates…`)
await sleep(holdMs)

const updates: Array<
  [string, Partial<GameFacts>, Parameters<typeof gameCard>[2]]
> = [
  ['clock', { segmentLabel: 'Q4 3:40' }, null],
  [
    'score',
    { score: { away: 20, home: 24 }, segmentLabel: 'Q4 1:42' },
    {
      id: 'p1',
      headline: 'Touchdown',
      text: 'Nix 18-yd pass to Sutton',
      at: Date.now(),
    },
  ],
  [
    'go-ahead',
    { score: { away: 27, home: 24 }, segmentLabel: 'Q4 0:19' },
    {
      id: 'p2',
      headline: 'Touchdown',
      text: 'Mahomes 9-yd run',
      at: Date.now(),
    },
  ],
]
let previous = first.content
for (const [i, [name, facts, play]] of updates.entries()) {
  if (i > 0) await sleep(stepMs)
  const next = card(facts, play).content
  const body = Object.fromEntries(
    Object.entries(next).filter(
      ([k, v]) => previous[k as keyof typeof next] !== v,
    ),
  )
  await delivered(name, (key) => client.update(id, body, key))
  previous = next
}

await sleep(stepMs)
const final = card({
  status: 'final',
  score: { away: 27, home: 24 },
  segmentLabel: null,
})
await delivered('end', (key) =>
  client.end(id, { ...final.end!, dismissAfterSeconds: 60 }, key),
)
console.log(
  'Done: the Final card dismisses itself in a minute (if the end was delivered; otherwise it expires in 15).',
)
