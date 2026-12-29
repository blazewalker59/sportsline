/**
 * An error as the admin screen may show it (docs/adr/0018). What's stored
 * can name a person's market, league or page: Kalshi's words quote tickers,
 * a failed query lists its values, a browser's report says where they were.
 * So only its shape leaves the server; the whole of it stays in Workers
 * Logs. Pure.
 */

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
      // Tickers and ids: KXNBAGAME-26DEC28NYKBOS-NYK, gm_ab12, 48213377.
      .replace(/\b[A-Z0-9]{2,}(?:-[A-Z0-9.]+)+\b/g, '#')
      .replace(/\b[a-z]{2}_\w+/g, '#')
      .replace(/[$€£]?[\w.,]*\d[\w.,]*%?/g, (t) =>
        /^[1-5]\d\d$/.test(t) ? t : '#',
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
  const frames = stack.split('\n').flatMap((line) => {
    // "at name (file:1:2)" in Chrome and the Worker, "name@file:1:2" elsewhere.
    const m =
      /^\s*(?:at\s+(?:async\s+)?)?([\w$.<>]*)[\s(@]*(?:\S*\/)?([\w.-]+\.[a-z]{2,3})(?:\?[^\s:]*)?:(\d+):(\d+)\)?$/.exec(
        line,
      )
    return m ? [`${m[1] || '…'} ${m[2]}:${m[3]}:${m[4]}`] : []
  })
  return [...where, ...frames].join('\n') || null
}
