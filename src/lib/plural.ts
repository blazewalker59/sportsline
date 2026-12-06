/**
 * A noun for a count: "1 contract", "2 contracts", "1.5 contracts". Pure;
 * shared by the server's messages and the web's copy.
 */

/** `one` when `n` is exactly 1, else `many` (by default `one` + "s"). */
export function plural(n: number, one: string, many = `${one}s`): string {
  return n === 1 ? one : many
}

/** The count and its noun: `pluralize(3, 'game')` is "3 games". */
export function pluralize(n: number, one: string, many = `${one}s`): string {
  return `${n} ${plural(n, one, many)}`
}
