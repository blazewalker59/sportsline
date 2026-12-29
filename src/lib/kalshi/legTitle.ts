/** Reading a game market's title, as Kalshi writes them. Pure. */

export const cleanTitle = (title: string) =>
  title
    .replace(/\s*\(Protected\)/i, '')
    .replace(/^Full Game: /i, '')
    .replace(/\?$/, '')
    .trim()

/** "New York wins", "Arizona vs Los Angeles C … game: Arizona wins": who. */
export const WINS = /(?:^|: )([^:]+?) wins$/i

/** "Washington vs Texas Winner": who is the market's own side. */
export const WINNER = / winner$/i

/** "Boston wins by over 11.5 points": who, and by what. */
export const SPREAD = /^(.+?) wins by (?:over|more than) ([\d.]+)/i

/**
 * "Over 45.5 points scored", "Will there be over 57.5 points scored",
 * "Buffalo over 35.5 points scored": whose (or ''), and the line in words.
 */
export const TOTAL =
  /^(?:will there be )?(.*?)\s*\bover ([\d.]+ .+?)(?: scored)?$/i
