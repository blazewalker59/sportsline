/**
 * An Alert's words as a Live Activity card says them: short, and never an
 * amount of money, since a card stays on the Lock Screen. Pure.
 */

import type { AlertMessage } from '@/lib/push/alerts'

export function cut(text: string, max: number): string {
  const chars = [...text]
  return chars.length > max
    ? `${chars
        .slice(0, max - 1)
        .join('')
        .trimEnd()}…`
    : text
}

const MONEY = /\s*[+−-]?\$\s?\d[\d,]*(?:\.\d+)?/g

/** Drops amounts, and a part that was only about one ("pays $25.00"). */
export function withoutMoney(text: string): string {
  return text
    .split(' · ')
    .flatMap((part) => {
      if (!part.includes('$')) return [part]
      const rest = part.replace(MONEY, '').trim()
      return rest && !/^pays$/i.test(rest) && !rest.includes('$') ? [rest] : []
    })
    .join(' · ')
}

export interface CardWords {
  /** The card's line: "Your Allen · Touchdown". */
  line: string
  /** The push's own alert, which an Apple Watch shows. */
  title: string
  body: string
}

export function cardWords(
  message: Pick<AlertMessage, 'title' | 'body'>,
): CardWords {
  const title = withoutMoney(message.title)
  const body = withoutMoney(message.body)
  // "FANTASY · Your Allen · Touchdown": the card shows why by itself.
  const said = title.replace(/^(?:FOLLOWING|PREDICTION|FANTASY) · /, '')
  // "Won", "Settled" and "Final" alone don't say what.
  const line = /^(?:Won|Lost|Settled)$/.test(said)
    ? `${body} · ${said}`
    : said === 'Final'
      ? body
      : said
  return {
    line: cut(line, 90),
    title: cut(title, 100),
    body: cut(body, 180),
  }
}
