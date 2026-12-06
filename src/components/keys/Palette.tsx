/**
 * ⌘K: one box to jump anywhere or run anything. Screens, the keymap's
 * commands (with their keys), and what's loaded on screen now (games,
 * teams, players, leagues, Predictions, Matchups: usePaletteItems), plus
 * Teams and Players found by name (the Follows search). ↑ ↓ choose,
 * Return runs, Esc closes; the keyboard goes back where it was.
 */

import { useQuery } from '@tanstack/react-query'
import { useRouter } from '@tanstack/react-router'
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import type { PaletteItem } from './Keyboard'
import type { Command, CommandId } from '@/lib/keys/keymap'
import { COMMANDS, chordLabel, commandById } from '@/lib/keys/keymap'
import { followablesQuery } from '@/lib/viewer/queries'
import { cn } from '@/lib/utils'

/** Rows shown at most (the box narrows them as you type). */
const LIMIT = 60

type Row = PaletteItem & { keys?: string }

const SCREEN_COMMANDS = new Set([
  'app.timeline',
  'app.predictions',
  'app.fantasy',
])

/** Every word of the query somewhere in it; earlier and whole-word first. */
export function rankItems<
  T extends Pick<PaletteItem, 'label' | 'keywords' | 'group'>,
>(items: ReadonlyArray<T>, query: string): Array<T> {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean)
  if (words.length === 0) return [...items]
  const scored: Array<{ item: T; score: number; i: number }> = []
  items.forEach((item, i) => {
    const label = item.label.toLowerCase()
    const hay = `${label} ${item.keywords?.toLowerCase() ?? ''} ${item.group.toLowerCase()}`
    if (!words.every((w) => hay.includes(w))) return
    let score = 0
    for (const w of words) {
      if (label.startsWith(w)) score += 3
      else if (
        new RegExp(`\\b${w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`).test(label)
      )
        score += 2
      else if (label.includes(w)) score += 1
    }
    scored.push({ item, score, i })
  })
  return scored
    .sort((a, b) => b.score - a.score || a.i - b.i)
    .map((s) => s.item)
}

export function Palette({
  items,
  mac,
  onRun,
  onClose,
}: {
  items: ReadonlyArray<PaletteItem>
  mac: boolean
  onRun: (id: CommandId) => void
  onClose: () => void
}) {
  const router = useRouter()
  const [query, setQuery] = useState('')
  const [at, setAt] = useState(0)
  const input = useRef<HTMLInputElement>(null)
  const list = useRef<HTMLUListElement>(null)
  const listId = useId()
  const opener = useRef<HTMLElement | null>(null)

  // The keyboard comes back to what had it.
  useLayoutEffect(() => {
    opener.current = document.activeElement as HTMLElement | null
    input.current?.focus()
    return () => {
      const back = opener.current
      if (back?.isConnected && back !== document.body)
        back.focus({ preventScroll: true })
    }
  }, [])

  const q = query.trim()
  const found = useQuery({ ...followablesQuery(q), enabled: q.length >= 2 })

  const rows = useMemo((): Array<Row> => {
    const close = (fn: () => void) => () => {
      onClose()
      fn()
    }
    const screens: Array<Row> = (
      [
        ['/', 'Timeline', 'app.timeline'],
        ['/predictions', 'Predictions', 'app.predictions'],
        ['/fantasy', 'Fantasy', 'app.fantasy'],
        ['/follows', 'Follows', null],
        ['/reactions', 'Reactions', null],
        ['/alerts', 'Alerts', null],
        ['/agents', 'Agents', null],
      ] as const
    ).map(([to, label, command]) => ({
      id: `screen:${to}`,
      group: 'Screens',
      label,
      keys: command
        ? chordLabel(commandById(command).keys[0]!, mac)
        : undefined,
      run: close(() => void router.navigate({ to })),
    }))
    // The screens' own commands are the Screens rows.
    const commands: Array<Row> = (COMMANDS as ReadonlyArray<Command>)
      .filter((c) => c.palette && !SCREEN_COMMANDS.has(c.id))
      .map((c) => ({
        id: `command:${c.id}`,
        group: 'Commands',
        label: c.name,
        keys: c.keys.length > 0 ? chordLabel(c.keys[0]!, mac) : undefined,
        run: close(() => onRun(c.id as CommandId)),
      }))
    const loaded: Array<Row> = items.map((i) => ({
      ...i,
      run: close(i.run),
    }))
    const remote: Array<Row> = (found.data ?? [])
      .filter((f) => f.follow.kind !== 'league')
      .filter(
        (f) =>
          !loaded.some(
            (l) =>
              l.id ===
              (f.follow.kind === 'team'
                ? `team:${f.follow.teamId}`
                : f.follow.kind === 'player'
                  ? `player:${f.follow.playerId}`
                  : ''),
          ),
      )
      .map((f) => {
        const follow = f.follow
        return {
          id:
            follow.kind === 'team'
              ? `team:${follow.teamId}`
              : `player:${follow.kind === 'player' ? follow.playerId : ''}`,
          group: follow.kind === 'team' ? 'Teams' : 'Players',
          label: f.label,
          hint: f.detail ?? f.league.toUpperCase(),
          run: close(() =>
            follow.kind === 'team'
              ? void router.navigate({
                  to: '/teams/$teamId',
                  params: { teamId: follow.teamId },
                })
              : follow.kind === 'player'
                ? void router.navigate({
                    to: '/players/$playerId',
                    params: { playerId: follow.playerId },
                  })
                : undefined,
          ),
        }
      })
    const ranked = rankItems([...screens, ...commands, ...loaded], q)
    // Found by name on the server: already matched, after what's here.
    return [...ranked, ...remote].slice(0, LIMIT)
  }, [items, q, found.data, mac, onClose, onRun, router])

  useEffect(() => setAt(0), [q])
  const current = rows.at(Math.min(at, rows.length - 1))
  useEffect(() => {
    list.current
      ?.querySelector('[aria-selected="true"]')
      ?.scrollIntoView?.({ block: 'nearest' })
  }, [at])

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown' || (e.ctrlKey && e.key === 'n')) {
      e.preventDefault()
      setAt((i) => Math.min(rows.length - 1, i + 1))
    } else if (e.key === 'ArrowUp' || (e.ctrlKey && e.key === 'p')) {
      e.preventDefault()
      setAt((i) => Math.max(0, i - 1))
    } else if (e.key === 'Enter') {
      e.preventDefault()
      current?.run()
    } else if (e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      onClose()
    } else if (e.key === 'Tab') {
      // Nothing else to reach in here: the box keeps the keyboard.
      e.preventDefault()
    }
  }

  let lastGroup = ''
  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center px-4 pt-[12vh]">
      <button
        type="button"
        tabIndex={-1}
        aria-label="Close"
        onClick={onClose}
        className="absolute inset-0 cursor-default bg-black/30"
      />
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Command palette"
        className="panel relative flex max-h-[70vh] w-full max-w-xl flex-col overflow-hidden rounded-sheet border border-border bg-surface shadow-[inset_0_1px_0_var(--key-highlight),0_24px_48px_-20px_var(--key-shade)]"
        onKeyDown={onKeyDown}
      >
        <div className="flex items-center gap-2 border-b border-border px-4">
          <span aria-hidden="true" className="text-muted">
            ⌕
          </span>
          <input
            ref={input}
            role="combobox"
            aria-expanded="true"
            aria-controls={listId}
            aria-activedescendant={
              current ? `${listId}-${current.id}` : undefined
            }
            aria-autocomplete="list"
            aria-label="Jump to or run"
            placeholder="Jump to a game, team, player, Prediction… or run a command"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            className="h-12 min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-muted"
          />
          <kbd className="rounded-[5px] border border-border px-1.5 font-label text-[10px] text-muted">
            Esc
          </kbd>
        </div>
        <ul
          ref={list}
          id={listId}
          role="listbox"
          aria-label="Results"
          className="overflow-y-auto py-1.5"
        >
          {rows.length === 0 && (
            <li className="px-4 py-6 text-center text-sm text-muted">
              {found.isFetching ? 'Searching…' : 'Nothing matches.'}
            </li>
          )}
          {rows.map((r, i) => {
            const head = r.group !== lastGroup
            lastGroup = r.group
            const selected = r === current
            return (
              <li key={r.id} role="presentation">
                {head && (
                  <div
                    role="presentation"
                    className="px-4 pt-2.5 pb-1 font-label text-3xs font-bold text-muted uppercase"
                  >
                    {r.group}
                  </div>
                )}
                <div
                  id={`${listId}-${r.id}`}
                  role="option"
                  aria-selected={selected}
                  onPointerMove={() => setAt(i)}
                  onClick={() => r.run()}
                  className={cn(
                    'mx-1.5 flex cursor-pointer items-center gap-3 rounded-control px-2.5 py-2 text-sm',
                    selected && 'well',
                  )}
                >
                  <span className="min-w-0 flex-1 truncate font-medium">
                    {r.label}
                  </span>
                  {r.hint && (
                    <span className="max-w-[45%] shrink-0 truncate font-label text-3xs text-muted uppercase">
                      {r.hint}
                    </span>
                  )}
                  {r.keys && (
                    <kbd className="shrink-0 rounded-[5px] border border-border px-1.5 font-label text-[10px] text-muted">
                      {r.keys}
                    </kbd>
                  )}
                </div>
              </li>
            )
          })}
        </ul>
      </div>
    </div>
  )
}
