/**
 * Every sideways row (live board, narrowing cards, chips, day strip, league
 * bar, tabs, box scores) uses the one `rail` utility, which scrolls on x
 * only: overflow-x: auto alone computes overflow-y to auto, and a card
 * pressed a pixel down made the rail draggable vertically on a phone.
 */

import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

const root = join(__dirname, '..', '..')
const css = readFileSync(join(root, 'styles.css'), 'utf8')

function rail(): Record<string, string> {
  const block = /@utility rail \{([^}]*)\}/.exec(css)
  expect(block).not.toBeNull()
  return Object.fromEntries(
    block![1]
      .split(';')
      .map((d) => d.trim())
      .filter(Boolean)
      .map((d) => d.split(':').map((p) => p.trim()) as [string, string]),
  )
}

function sources(dir: string): Array<string> {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    if (statSync(path).isDirectory())
      return name === '__tests__' ? [] : sources(path)
    return /\.tsx?$/.test(name) ? [path] : []
  })
}

describe('the rail utility', () => {
  it('scrolls sideways only and leaves vertical swipes to the page', () => {
    const d = rail()
    expect(d['overflow-x']).toBe('auto')
    expect(d['overflow-y']).toBe('hidden')
    expect(d['overscroll-behavior-x']).toBe('contain')
    // Never pan-x alone: that would trap vertical page scrolling.
    expect(d['touch-action']).toBe('manipulation')
  })

  it('is the only way a component scrolls sideways', () => {
    const offenders = sources(root).filter((f) =>
      /\boverflow-x-(auto|scroll)\b/.test(readFileSync(f, 'utf8')),
    )
    expect(offenders).toEqual([])
  })
})
