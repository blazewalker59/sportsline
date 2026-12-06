/**
 * The web's one keymap, after the native app's (native/src/keys/mod.rs,
 * research/native-keyboard-spec.md): every command, its keys, where it
 * applies and how the help groups it. The key handler, the ⌘/ help, the
 * ⌘K palette and the keycap hints on buttons all read this table, so a
 * key, its help row and its badge can't drift apart. Pure.
 *
 * Adapted to the browser: `mod` is ⌘ on a Mac and Ctrl elsewhere, and no
 * command takes a key the browser owns (BROWSER_RESERVED; the conflict
 * test fails if one does). ⌘1–9 switch the browser's tabs, so the screens
 * are 1, 2 and 3. Plain keys never fire while typing in a field.
 */

export type Context =
  /** Always (even over the palette or a sheet's own keys don't apply). */
  | 'global'
  /** On the Timeline. */
  | 'timeline'
  /** While a list item (a Play) has the keyboard. */
  | 'list'
  /** While a Prediction is open (pane or sheet). */
  | 'prediction'

export interface Command {
  /** Stable id, `area.verb`; buttons name it in `data-command`. */
  id: string
  /** As the help and the palette show it. */
  name: string
  /**
   * Chords: `mod+k`, `shift+/`, `j`, `arrowdown`, `[`, `{`. The first is
   * the one the help, palette and badges show.
   */
  keys: ReadonlyArray<string>
  context: Context
  /** Listed in the palette (a command that needs a focused item isn't). */
  palette?: boolean
}

export const COMMANDS = [
  // Global
  {
    id: 'app.palette',
    name: 'Command palette',
    keys: ['mod+k'],
    context: 'global',
  },
  {
    id: 'app.help',
    name: 'Keyboard shortcuts',
    keys: ['?', 'mod+/'],
    context: 'global',
    palette: true,
  },
  {
    id: 'app.timeline',
    name: 'Go to the Timeline',
    keys: ['1'],
    context: 'global',
    palette: true,
  },
  {
    id: 'app.predictions',
    name: 'Go to Predictions',
    keys: ['2'],
    context: 'global',
    palette: true,
  },
  {
    id: 'app.fantasy',
    name: 'Go to Fantasy',
    keys: ['3'],
    context: 'global',
    palette: true,
  },
  {
    id: 'app.hints',
    name: 'Show shortcuts on buttons',
    keys: [],
    context: 'global',
    palette: true,
  },
  // Lists
  {
    id: 'list.next',
    name: 'Next item',
    keys: ['j', 'arrowdown'],
    context: 'list',
  },
  {
    id: 'list.previous',
    name: 'Previous item',
    keys: ['k', 'arrowup'],
    context: 'list',
  },
  {
    id: 'list.react',
    name: 'React to the play',
    keys: ['e'],
    context: 'list',
  },
  {
    id: 'list.follow',
    name: 'Follow or unfollow its team',
    keys: ['f'],
    context: 'list',
  },
  // Timeline
  {
    id: 'timeline.previous-scope',
    name: 'Previous tab',
    keys: ['['],
    context: 'timeline',
    palette: true,
  },
  {
    id: 'timeline.next-scope',
    name: 'Next tab',
    keys: [']'],
    context: 'timeline',
    palette: true,
  },
  {
    id: 'timeline.previous-narrowing',
    name: 'Show only the previous game, Prediction or Matchup',
    keys: ['{'],
    context: 'timeline',
    palette: true,
  },
  {
    id: 'timeline.next-narrowing',
    name: 'Show only the next game, Prediction or Matchup',
    keys: ['}'],
    context: 'timeline',
    palette: true,
  },
  {
    id: 'timeline.clear-narrowing',
    name: 'Show everything',
    keys: ['mod+backspace', 'escape'],
    context: 'timeline',
    palette: true,
  },
  {
    id: 'timeline.highlights',
    name: 'Highlights on or off',
    keys: ['h'],
    context: 'timeline',
    palette: true,
  },
  {
    id: 'timeline.day',
    name: 'Choose a day',
    keys: ['d'],
    context: 'timeline',
    palette: true,
  },
  {
    id: 'timeline.new',
    name: 'Jump to where you left off',
    keys: ['n'],
    context: 'timeline',
    palette: true,
  },
  // Predictions
  {
    id: 'prediction.cash-out',
    name: 'Cash out…',
    keys: ['c'],
    context: 'prediction',
    palette: true,
  },
] as const satisfies ReadonlyArray<Command>

export type CommandId = (typeof COMMANDS)[number]['id']

export const commandById = (id: CommandId): Command =>
  COMMANDS.find((c) => c.id === id)!

/** How the help titles each context, in its order. */
export const CONTEXT_TITLES: Record<Context, string> = {
  global: 'Global',
  list: 'Lists',
  timeline: 'Timeline',
  prediction: 'Predictions',
}

/**
 * Keys the browser (or the OS) owns: reload, close, address bar, tabs,
 * find, print, save, history, zoom, bookmarks, select all, copy and paste.
 * The keymap must never take one.
 */
export const BROWSER_RESERVED: ReadonlyArray<string> = [
  'mod+r',
  'mod+shift+r',
  'mod+w',
  'mod+shift+w',
  'mod+q',
  'mod+l',
  'mod+t',
  'mod+shift+t',
  'mod+n',
  'mod+shift+n',
  'mod+f',
  'mod+g',
  'mod+p',
  'mod+s',
  'mod+o',
  'mod+d',
  'mod+h',
  'mod+m',
  'mod+y',
  'mod+a',
  'mod+c',
  'mod+v',
  'mod+x',
  'mod+z',
  'mod+shift+z',
  'mod+[',
  'mod+]',
  'mod+arrowleft',
  'mod+arrowright',
  'mod+=',
  'mod+-',
  'mod+0',
  ...Array.from({ length: 9 }, (_, i) => `mod+${i + 1}`),
  'mod+tab',
  'mod+shift+tab',
  'mod+,',
  'f5',
  'f11',
  'f12',
  'alt+arrowleft',
  'alt+arrowright',
]

// ─── Chords ─────────────────────────────────────────────────────────────────

export interface Chord {
  mod: boolean
  shift: boolean
  alt: boolean
  key: string
}

/** Symbols typed with Shift, whose own key already says so. */
const SHIFTED = new Set('?{}!@#$%^&*()_+|:"<>~'.split(''))

export function parseChord(chord: string): Chord {
  const parts = chord.toLowerCase().split('+')
  // "mod++" would be the plus key; none here.
  const key = parts.pop()!
  return {
    mod: parts.includes('mod'),
    shift: parts.includes('shift'),
    alt: parts.includes('alt'),
    key,
  }
}

/** One chord's canonical form, for comparing ("shift+/" is "?"). */
export function canonical(chord: string): string {
  const c = parseChord(chord)
  let key = c.key
  let shift = c.shift
  if (shift && key === '/') {
    key = '?'
    shift = false
  }
  if (shift && key === '[') {
    key = '{'
    shift = false
  }
  if (shift && key === ']') {
    key = '}'
    shift = false
  }
  return [c.mod && 'mod', shift && 'shift', c.alt && 'alt', key]
    .filter(Boolean)
    .join('+')
}

export interface KeyLike {
  key: string
  metaKey: boolean
  ctrlKey: boolean
  altKey: boolean
  shiftKey: boolean
}

/** Whether a key event is this chord, on this platform. */
export function matches(e: KeyLike, chord: string, mac: boolean): boolean {
  const c = parseChord(canonical(chord))
  const key = e.key.length === 1 ? e.key.toLowerCase() : e.key.toLowerCase()
  if (key !== c.key) return false
  const mod = mac ? e.metaKey : e.ctrlKey
  // The other platform's modifier (Ctrl on a Mac) is never ours.
  const other = mac ? e.ctrlKey : e.metaKey
  if (mod !== c.mod || other || e.altKey !== c.alt) return false
  // "?" and "{" arrive with Shift held: it's part of the key.
  if (SHIFTED.has(c.key)) return true
  return e.shiftKey === c.shift
}

/** The command a key event runs among `commands`, if any. */
export function commandFor(
  e: KeyLike,
  mac: boolean,
  commands: ReadonlyArray<Command> = COMMANDS,
): Command | null {
  return commands.find((c) => c.keys.some((k) => matches(e, k, mac))) ?? null
}

const KEY_GLYPHS: Record<string, string> = {
  arrowdown: '↓',
  arrowup: '↑',
  arrowleft: '←',
  arrowright: '→',
  backspace: '⌫',
  escape: 'Esc',
  enter: '↩',
  ' ': 'Space',
}

/** A chord as a keycap reads: "⌘K", "Ctrl+K", "?", "J", "Esc". */
export function chordLabel(chord: string, mac: boolean): string {
  const c = parseChord(chord)
  const key = KEY_GLYPHS[c.key] ?? c.key.toUpperCase()
  if (mac)
    return `${c.mod ? '⌘' : ''}${c.alt ? '⌥' : ''}${c.shift ? '⇧' : ''}${key}`
  return [c.mod && 'Ctrl', c.alt && 'Alt', c.shift && 'Shift', key]
    .filter(Boolean)
    .join('+')
}

/** For `aria-keyshortcuts`: "Meta+K", "Control+K", "Shift+?". */
export function ariaShortcut(chord: string, mac: boolean): string {
  const c = parseChord(chord)
  const key = c.key.length === 1 ? c.key.toUpperCase() : c.key
  return [
    c.mod && (mac ? 'Meta' : 'Control'),
    c.alt && 'Alt',
    c.shift && 'Shift',
    key.replace(/^arrow(\w)/, (_, d: string) => `Arrow${d.toUpperCase()}`),
  ]
    .filter(Boolean)
    .join('+')
}

/** Commands that can be live together and share a key: none allowed. */
export function conflicts(
  commands: ReadonlyArray<Command> = COMMANDS,
): Array<[string, string, string]> {
  const out: Array<[string, string, string]> = []
  const together = (a: Context, b: Context) =>
    a === b || a === 'global' || b === 'global' || a === 'list' || b === 'list'
  for (let i = 0; i < commands.length; i++)
    for (let j = i + 1; j < commands.length; j++) {
      const a = commands[i]
      const b = commands[j]
      if (!together(a.context, b.context)) continue
      for (const k of a.keys)
        if (b.keys.some((l) => canonical(l) === canonical(k)))
          out.push([a.id, b.id, k])
    }
  return out
}

/** Commands taking a key the browser owns: none allowed. */
export function reservedClashes(
  commands: ReadonlyArray<Command> = COMMANDS,
): Array<[string, string]> {
  const reserved = new Set(BROWSER_RESERVED.map(canonical))
  return commands.flatMap((c) =>
    c.keys
      .filter((k) => reserved.has(canonical(k)))
      .map((k): [string, string] => [c.id, k]),
  )
}

/** Whether the platform's mod key is ⌘. */
export function isMac(): boolean {
  if (typeof navigator === 'undefined') return true
  const platform =
    (navigator as Navigator & { userAgentData?: { platform?: string } })
      .userAgentData?.platform ??
    navigator.platform ??
    ''
  return /mac|iphone|ipad|ipod/i.test(platform || navigator.userAgent)
}
