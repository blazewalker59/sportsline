/**
 * An error as it may be kept, logged, pushed to the owner or shown to them
 * (docs/adr/0018). What's thrown can name a person's market, league or
 * page: Kalshi's words quote tickers, a failed query lists its values, a
 * browser's report says where they were. So only its shape goes anywhere;
 * the whole of it is never written down. Pure.
 */

export function messageOf(error: unknown): string {
  if (error instanceof Error) return error.message || error.name
  return typeof error === 'string' ? error : JSON.stringify(error)
}

/** An error in a line that names nobody and nothing of theirs. */
export function safeMessage(error: unknown): string {
  return redactMessage(messageOf(error))
}

/** The first line up to any payload, with every value in it taken out. */
export function redactMessage(message: string): string {
  return (
    message
      .split(/[\n{[?]|\bparams:/, 1)[0]
      .replace(/https?:\/\/([^\s/"'<>()]+)[^\s"'<>()]*/g, '$1')
      .replace(/"[^"]*"?|“[^”]*”?|`[^`]*`?/g, '“…”')
      // An apostrophe inside a word isn't a quote.
      .replace(/(?<!\w)'[^']*'?/g, '“…”')
      .replace(/\S+@\S+/g, '…')
      .replace(/(?<![\w.])\/[^\s:,)]+/g, '/…')
      // What a service answered about that address.
      .replace(/(\/…):.*$/, '$1')
      // Tickers and ids: KXNBAGAME-26DEC28NYKBOS-NYK, gm_ab12, 48213377.
      .replace(/\b[A-Z0-9]{2,}(?:-[A-Z0-9.]+)+\b/g, '#')
      .replace(/\b[a-z]{2}_\w+/g, '#')
      .replace(/[$€£]?[\w.,]*\d[\w.,]*%?/g, (t) =>
        /^(?:[1-5]\d\d|D1_[A-Z]+)$/.test(t) ? t : '#',
      )
      .replace(/[\s:]+$/, '')
      .replace(/\s+/g, ' ')
      .trim()
      .slice(0, 160) || 'Error'
  )
}

/** What a report says about the code, never about whose data it had. */
const CODE_KEYS = ['fn', 'step', 'source', 'kind'] as const

/** Where in the code it happened: `step`s and stack frames, or null. */
export function redactDetails(
  context: Record<string, unknown> | null,
): string | null {
  if (!context) return null
  const where = CODE_KEYS.flatMap((key) => {
    const value = context[key]
    return typeof value === 'string' && /^[A-Za-z][A-Za-z_-]{0,59}$/.test(value)
      ? [`${key}: ${value}`]
      : []
  })
  const stack = typeof context.stack === 'string' ? context.stack : ''
  return [...where, ...framesOf(stack)].join('\n') || null
}

/** A stack's functions and lines, without the message it starts with. */
function framesOf(stack: string): Array<string> {
  return stack.split('\n').flatMap((line) => {
    // "at name (file:1:2)" in Chrome and the Worker, "name@file:1:2" elsewhere.
    const m =
      /^\s*(?:at\s+(?:async\s+)?)?([\w$.<>…]*)[\s(@]*(?:\S*\/)?([\w.-]+\.[a-z]{2,3})(?:\?[^\s:]*)?:(\d+):(\d+)\)?$/.exec(
        line,
      )
    return m ? [`${m[1] || '…'} ${m[2]}:${m[3]}:${m[4]}`] : []
  })
}

/** A report's details worth keeping: what they are, and how each may look. */
const WORD = /^[A-Za-z][A-Za-z_-]{0,59}$/
const KEPT: Record<string, RegExp> = {
  ...Object.fromEntries(CODE_KEYS.map((key) => [key, WORD])),
  scope: WORD,
  tool: WORD,
  league: WORD,
  provider: WORD,
  sportsDay: /^\d{4}-\d\d-\d\d$/,
  // A Game, never whose it was: no Viewer is kept beside it.
  gameId: /^gm_\w{1,60}$/,
}

/**
 * What's kept of a report's details: where in the code, which League and
 * Game, and counts. Never whose it was, nor any id, address or words of
 * theirs; anything not named above is dropped.
 */
export function safeContext(
  context: Record<string, unknown>,
): Record<string, string | number> {
  const out: Record<string, string | number> = {}
  for (const [key, value] of Object.entries(context)) {
    if (typeof value === 'number') out[key] = value
    else if (typeof value !== 'string') continue
    else if (key in KEPT) {
      if (KEPT[key].test(value)) out[key] = value
    } else if (key === 'job') out.job = value.split(':', 1)[0]
    else if (key === 'path') out.path = safePath(value)
    else if (key === 'stack') out.stack = framesOf(value).join('\n')
  }
  return out
}

/** A page's or an endpoint's address without the ids in it, or its query. */
function safePath(path: string): string {
  return path
    .split(/[?#]/, 1)[0]
    .split('/')
    .map((part) => (/^(?:[a-z-]{0,30}|v\d)$/.test(part) ? part : '…'))
    .join('/')
    .slice(0, 200)
}
