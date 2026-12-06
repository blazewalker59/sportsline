import { describe, expect, it } from 'vitest'
import type { Command } from '@/lib/keys/keymap'
import {
  BROWSER_RESERVED,
  COMMANDS,
  ariaShortcut,
  canonical,
  chordLabel,
  commandFor,
  conflicts,
  matches,
  reservedClashes,
} from '@/lib/keys/keymap'

const key = (
  k: string,
  mods: Partial<Record<'meta' | 'ctrl' | 'alt' | 'shift', boolean>> = {},
) => ({
  key: k,
  metaKey: mods.meta ?? false,
  ctrlKey: mods.ctrl ?? false,
  altKey: mods.alt ?? false,
  shiftKey: mods.shift ?? false,
})

describe('the keymap', () => {
  it('has no two commands sharing a key where both can be live', () => {
    expect(conflicts()).toEqual([])
  })

  it('takes no key the browser owns (reload, close, address bar, tabs…)', () => {
    expect(reservedClashes()).toEqual([])
    for (const k of ['mod+r', 'mod+w', 'mod+l', 'mod+t', 'mod+1', 'mod+f'])
      expect(BROWSER_RESERVED.map(canonical)).toContain(k)
  })

  it('catches a conflict or a clash when one is added', () => {
    const extra: Array<Command> = [
      ...COMMANDS,
      { id: 'x.reload', name: 'Reload', keys: ['mod+r'], context: 'timeline' },
      { id: 'x.help', name: 'Help', keys: ['shift+/'], context: 'timeline' },
    ]
    expect(reservedClashes(extra)).toEqual([['x.reload', 'mod+r']])
    // "shift+/" is "?", already the help's.
    expect(conflicts(extra)).toContainEqual(['app.help', 'x.help', '?'])
  })

  it('lets two screens give one key different meanings', () => {
    const a: Command = { id: 'a', name: 'A', keys: ['x'], context: 'timeline' }
    const b: Command = {
      id: 'b',
      name: 'B',
      keys: ['x'],
      context: 'prediction',
    }
    expect(conflicts([a, b])).toEqual([])
  })

  it('every command has a unique id and a name', () => {
    const ids = COMMANDS.map((c) => c.id)
    expect(new Set(ids).size).toBe(ids.length)
    for (const c of COMMANDS) expect(c.name.length).toBeGreaterThan(0)
  })
})

describe('chords', () => {
  it('mod is ⌘ on a Mac and Ctrl elsewhere', () => {
    expect(matches(key('k', { meta: true }), 'mod+k', true)).toBe(true)
    expect(matches(key('k', { ctrl: true }), 'mod+k', true)).toBe(false)
    expect(matches(key('k', { ctrl: true }), 'mod+k', false)).toBe(true)
    expect(matches(key('k', { meta: true }), 'mod+k', false)).toBe(false)
    expect(matches(key('k'), 'mod+k', true)).toBe(false)
  })

  it('a plain key is plain: J with ⌘ held is the browser’s', () => {
    expect(matches(key('j'), 'j', true)).toBe(true)
    expect(matches(key('J', { shift: true }), 'j', true)).toBe(false)
    expect(matches(key('j', { meta: true }), 'j', true)).toBe(false)
  })

  it('symbols typed with Shift match their own key', () => {
    expect(matches(key('?', { shift: true }), '?', true)).toBe(true)
    expect(matches(key('{', { shift: true }), '{', true)).toBe(true)
    expect(commandFor(key('}', { shift: true }), true)?.id).toBe(
      'timeline.next-narrowing',
    )
    expect(commandFor(key('/', { meta: true }), true)?.id).toBe('app.help')
    expect(commandFor(key('Backspace', { meta: true }), true)?.id).toBe(
      'timeline.clear-narrowing',
    )
    expect(commandFor(key('r', { meta: true }), true)).toBeNull()
  })

  it('reads as keycaps and for assistive tech', () => {
    expect(chordLabel('mod+k', true)).toBe('⌘K')
    expect(chordLabel('mod+k', false)).toBe('Ctrl+K')
    expect(chordLabel('mod+backspace', true)).toBe('⌘⌫')
    expect(chordLabel('arrowdown', true)).toBe('↓')
    expect(chordLabel('escape', false)).toBe('Esc')
    expect(ariaShortcut('mod+k', true)).toBe('Meta+K')
    expect(ariaShortcut('mod+k', false)).toBe('Control+K')
    expect(ariaShortcut('arrowdown', true)).toBe('ArrowDown')
  })
})
