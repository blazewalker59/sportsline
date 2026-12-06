/**
 * ? or ⌘/: every shortcut, grouped as the keymap groups them (the screen
 * you're on first), generated from the keymap so it can't drift. Type to
 * filter; Esc closes and the keyboard goes back to what opened it (Sheet).
 */

import { useRouterState } from '@tanstack/react-router'
import { useEffect, useRef, useState } from 'react'
import type { Command, Context } from '@/lib/keys/keymap'
import { COMMANDS, CONTEXT_TITLES, chordLabel } from '@/lib/keys/keymap'
import { Sheet } from '@/components/chat/Sheet'

/** Keys that aren't commands but work everywhere, for the help to list. */
const EXTRA: ReadonlyArray<{
  group: string
  name: string
  keys: Array<string>
}> = [
  {
    group: 'Lists',
    name: 'Open the play',
    keys: ['enter'],
  },
  {
    group: 'Lists',
    name: 'Move along a row of cards or chips',
    keys: ['arrowleft', 'arrowright'],
  },
  { group: 'Global', name: 'Close a sheet or the pane', keys: ['escape'] },
  { group: 'Global', name: 'Peek at the shortcuts on buttons', keys: ['mod'] },
]

/** The groups in order: the screen you're on first, then the rest. */
export function helpGroups(
  pathname: string,
  query = '',
  commands: ReadonlyArray<Command> = COMMANDS,
): Array<{
  title: string
  rows: Array<{ name: string; keys: Array<string> }>
}> {
  const here: Context =
    pathname === '/'
      ? 'timeline'
      : pathname.startsWith('/predictions')
        ? 'prediction'
        : 'global'
  const order: Array<Context> = [
    here,
    ...(['global', 'timeline', 'list', 'prediction'] as const).filter(
      (c) => c !== here,
    ),
  ]
  const q = query.trim().toLowerCase()
  const hit = (name: string, keys: ReadonlyArray<string>) =>
    !q ||
    name.toLowerCase().includes(q) ||
    keys.some((k) => k.toLowerCase() === q)
  return order
    .map((context) => {
      const title = CONTEXT_TITLES[context]
      const rows = [
        ...commands
          .filter((c) => c.context === context && c.keys.length > 0)
          .map((c) => ({ name: c.name, keys: [...c.keys] })),
        ...EXTRA.filter((x) => x.group === title).map((x) => ({
          name: x.name,
          keys: x.keys,
        })),
      ].filter((r) => hit(r.name, r.keys))
      return { title, rows }
    })
    .filter((g) => g.rows.length > 0)
}

export function ShortcutsHelp({
  mac,
  onClose,
}: {
  mac: boolean
  onClose: () => void
}) {
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const [query, setQuery] = useState('')
  const input = useRef<HTMLInputElement>(null)
  // After the sheet puts the keyboard on Done: the filter's the point.
  useEffect(() => {
    const id = requestAnimationFrame(() => input.current?.focus())
    return () => cancelAnimationFrame(id)
  }, [])
  const groups = helpGroups(pathname, query)
  const label = (k: string) =>
    k === 'mod' ? (mac ? '⌘' : 'Ctrl') : chordLabel(k, mac)
  return (
    <Sheet title="Keyboard shortcuts" onClose={onClose}>
      <div className="flex flex-col gap-4 pb-6">
        <input
          ref={input}
          type="search"
          aria-label="Filter shortcuts"
          placeholder="Filter"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          className="well h-10 rounded-control px-3 text-sm outline-none placeholder:text-muted"
        />
        {groups.length === 0 && (
          <p className="text-center text-sm text-muted">No shortcut matches.</p>
        )}
        {groups.map((g) => (
          <section key={g.title} aria-label={g.title}>
            <h3 className="mb-1.5 font-label text-3xs font-bold text-muted uppercase">
              {g.title}
            </h3>
            <dl className="flex flex-col divide-y divide-border rounded-card border border-border">
              {g.rows.map((r) => (
                <div
                  key={r.name}
                  className="flex items-center justify-between gap-3 px-3 py-2"
                >
                  <dt className="text-sm">{r.name}</dt>
                  <dd className="flex shrink-0 items-center gap-1">
                    {r.keys.map((k, i) => (
                      <span key={k} className="flex items-center gap-1">
                        {i > 0 && (
                          <span className="text-3xs text-muted">or</span>
                        )}
                        <kbd className="key inline-flex h-6 min-w-6 items-center justify-center rounded-[6px] px-1.5 font-label text-[11px] font-bold">
                          {label(k)}
                        </kbd>
                      </span>
                    ))}
                  </dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
      </div>
    </Sheet>
  )
}
