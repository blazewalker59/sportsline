/** A Fantasy league's row: whose it is, and where it's listed. Pure. */

/** The Viewer a league row id (or an id made from one) starts with. */
export const viewerOf = (leagueRowId: string): string =>
  leagueRowId.split('~', 1)[0]

/** As SQLite orders text, whatever the language. */
export const byText = (a: string, b: string): number =>
  a < b ? -1 : a > b ? 1 : 0

interface Listed {
  position: number | null
  enabled?: boolean
  sport?: string
  name: string
}

/** The Viewer's order; leagues they haven't placed after, by sport. */
export const byLeagueOrder = (a: Listed, b: Listed): number =>
  Number(a.position === null) - Number(b.position === null) ||
  (a.position ?? 0) - (b.position ?? 0) ||
  Number(b.enabled ?? 0) - Number(a.enabled ?? 0) ||
  byText(a.sport ?? '', b.sport ?? '') ||
  byText(a.name, b.name)
