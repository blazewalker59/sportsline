/**
 * Start times: one stored form, compared as times. Sources send them in
 * several forms (ESPN `2026-10-08T18:00Z`, MLB and NHL `…T18:00:00Z`, some
 * with milliseconds), and as text those sort wrong within a minute. Pure.
 */

/**
 * The canonical form of a start time: RFC 3339 in UTC to the second,
 * `2026-10-08T18:00:00Z` (the form most rows already have). A value that
 * doesn't parse is returned as it came.
 */
export function canonicalStart(value: string): string {
  const ms = Date.parse(value)
  if (Number.isNaN(ms)) return value
  return new Date(Math.floor(ms / 1000) * 1000)
    .toISOString()
    .replace('.000Z', 'Z')
}

/** Earlier start first, whatever form each is in (unparsable ones last). */
export function compareStarts(a: string, b: string): number {
  const x = Date.parse(a)
  const y = Date.parse(b)
  if (Number.isNaN(x) || Number.isNaN(y))
    return (
      Number(Number.isNaN(x)) - Number(Number.isNaN(y)) || a.localeCompare(b)
    )
  return x - y
}
