/**
 * The desktop keyboard (lib/keys/keymap.ts): one listener for the app's
 * shortcuts, the ⌘K palette and the shortcuts help, and keycap hints on
 * buttons. Mouse and touch users never notice it: plain keys never fire
 * while typing in a field or while a sheet has the keyboard, the browser's
 * own shortcuts are left alone, and hints show only with a pointer and
 * keyboard (the setting, or holding ⌘/Ctrl to peek).
 *
 * A command runs, in order:
 * 1. the newest handler a screen registered for it (useCommand) that
 *    doesn't decline (returns false);
 * 2. its built-in (the palette, help, screens, list moves, Follow);
 * 3. else a click on the first visible button that names it
 *    (`data-command`), exactly as the pointer would: so C opens Cash out's
 *    hold-to-confirm sheet and never confirms anything itself.
 */

import { useQueryClient } from '@tanstack/react-query'
import { useRouter } from '@tanstack/react-router'
import {
  createContext,
  use,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import { Palette } from './Palette'
import { ShortcutsHelp } from './ShortcutsHelp'
import type { CommandId } from '@/lib/keys/keymap'
import type { ViewerState } from '@/lib/viewer/read'
import type { ViewerFollow } from '@/lib/model/timeline'
import {
  ariaShortcut,
  chordLabel,
  commandById,
  commandFor,
  isMac,
} from '@/lib/keys/keymap'
import { useStoredValue } from '@/lib/useStoredValue'
import { VIEWER_KEY } from '@/lib/viewer/queries'
import { followKey, useSetFollow } from '@/lib/viewer/useViewer'
import { cn } from '@/lib/utils'

/** Something the palette can jump to or run. */
export interface PaletteItem {
  id: string
  /** Its heading in the palette: "Games", "Teams", "Predictions". */
  group: string
  label: string
  /** A second line, or what's on the right: a score, a league. */
  hint?: string
  /** More words it's found by. */
  keywords?: string
  run: () => void
}

type Run = (e: KeyboardEvent | null) => boolean | void

interface KeyboardApi {
  register: (id: CommandId, run: { current: Run }) => () => void
  setItems: (owner: string, items: ReadonlyArray<PaletteItem>) => void
  items: () => ReadonlyArray<PaletteItem>
  run: (id: CommandId) => boolean
  openPalette: () => void
  openHelp: () => void
  mac: boolean
}

const KeyboardContext = createContext<KeyboardApi | null>(null)

/** The setting: Settings → Keyboard → Show shortcuts on buttons. */
export const HINTS_KEY = 'sportsline:key-hints'

/** Holding ⌘/Ctrl this long peeks at the hints. */
const PEEK_MS = 450

/** The element a list's keys move among. */
export const NAV_ITEM = '[data-nav-item]'

/** Typing in a field: plain keys are its own. */
export function isTyping(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  if (target.isContentEditable) return true
  if (target instanceof HTMLTextAreaElement) return true
  if (target instanceof HTMLSelectElement) return true
  if (target instanceof HTMLInputElement)
    return ![
      'button',
      'checkbox',
      'radio',
      'range',
      'submit',
      'reset',
    ].includes(target.type)
  return false
}

/** A sheet, dialog or menu has the keyboard (it traps focus). */
function modalOpen(): boolean {
  return document.querySelector('[role="dialog"],[aria-modal="true"]') !== null
}

function visible(el: HTMLElement): boolean {
  if (el.closest('[inert],[hidden],[aria-hidden="true"]')) return false
  const check = (el as HTMLElement & { checkVisibility?: () => boolean })
    .checkVisibility
  return typeof check === 'function' ? check.call(el) : true
}

/** The first visible, enabled button naming the command. */
export function commandButton(id: CommandId): HTMLElement | null {
  for (const el of document.querySelectorAll<HTMLElement>(
    `[data-command="${id}"]`,
  ))
    if (!(el as HTMLButtonElement).disabled && visible(el)) return el
  return null
}

/**
 * Move the keyboard to the next (or previous) list item on screen, from
 * the focused one, else from the top of what's in view. Returns it.
 */
export function moveListFocus(delta: 1 | -1): HTMLElement | null {
  const all = [...document.querySelectorAll<HTMLElement>(NAV_ITEM)].filter(
    visible,
  )
  if (all.length === 0) return null
  const at = all.indexOf(document.activeElement as HTMLElement)
  let next: HTMLElement | undefined
  if (at >= 0) next = all[at + delta]
  else {
    // Nothing chosen yet: the first (or last) one in view.
    const inView = all.filter((el) => {
      const r = el.getBoundingClientRect()
      return r.bottom > 0 && r.top < window.innerHeight
    })
    const pool = inView.length > 0 ? inView : all
    next = delta === 1 ? pool[0] : pool[pool.length - 1]
  }
  if (!next) return null
  if (next.tabIndex < 0 && !next.hasAttribute('tabindex'))
    next.setAttribute('tabindex', '-1')
  next.focus({ preventScroll: true })
  next.scrollIntoView?.({ block: 'nearest' })
  return next
}

export function KeyboardProvider({ children }: { children: React.ReactNode }) {
  const router = useRouter()
  const queryClient = useQueryClient()
  const setFollow = useSetFollow()
  const mac = useMemo(isMac, [])
  const handlers = useRef(new Map<CommandId, Array<{ current: Run }>>())
  const paletteItems = useRef(new Map<string, ReadonlyArray<PaletteItem>>())
  const [palette, setPalette] = useState(false)
  const [help, setHelp] = useState(false)
  const [hintsSetting, setHintsSetting] = useStoredValue(HINTS_KEY)
  const hintsOn = hintsSetting === '1'
  const [peek, setPeek] = useState(false)
  const [keyboard, setKeyboard] = useState(false)

  const go = useCallback(
    (to: '/' | '/predictions' | '/fantasy') => void router.navigate({ to }),
    [router],
  )

  const toggleFollow = useCallback(
    (el: HTMLElement) => {
      const teamId = el.closest<HTMLElement>('[data-team-id]')?.dataset.teamId
      if (!teamId) return false
      const follow: ViewerFollow = { kind: 'team', teamId }
      const state = queryClient.getQueryData<ViewerState>(VIEWER_KEY)
      if (!state?.viewer) return false
      const following = state.follows.some(
        (f) => followKey(f.follow) === followKey(follow),
      )
      setFollow.mutate({ follow, following: !following })
      return true
    },
    [queryClient, setFollow],
  )

  const run = useCallback(
    (id: CommandId, e: KeyboardEvent | null = null): boolean => {
      const stack = handlers.current.get(id) ?? []
      for (let i = stack.length - 1; i >= 0; i--)
        if (stack[i].current(e) !== false) return true
      const active = document.activeElement as HTMLElement | null
      const onItem = Boolean(active?.matches(NAV_ITEM))
      switch (id) {
        case 'app.palette':
          setHelp(false)
          setPalette((v) => !v)
          return true
        case 'app.help':
          setPalette(false)
          setHelp(true)
          return true
        case 'app.timeline':
          go('/')
          return true
        case 'app.predictions':
          go('/predictions')
          return true
        case 'app.fantasy':
          go('/fantasy')
          return true
        case 'app.hints':
          setHintsSetting(hintsOn ? null : '1')
          return true
        case 'list.next':
        case 'list.previous':
          // The arrows scroll the page until a list item has the keyboard.
          if (e && e.key.startsWith('Arrow') && !onItem) return false
          return moveListFocus(id === 'list.next' ? 1 : -1) !== null
        case 'list.follow':
          return onItem && toggleFollow(active!)
        case 'timeline.new': {
          const marker =
            document.querySelector<HTMLElement>('[data-read-marker]')
          if (!marker) return false
          marker.scrollIntoView?.({ block: 'center' })
          const after =
            marker.parentElement?.querySelector<HTMLElement>(NAV_ITEM)
          if (after) {
            if (!after.hasAttribute('tabindex'))
              after.setAttribute('tabindex', '-1')
            after.focus({ preventScroll: true })
          }
          return true
        }
        default: {
          const button = commandButton(id)
          if (!button) return false
          button.click()
          return true
        }
      }
    },
    [go, toggleFollow, hintsOn, setHintsSetting],
  )

  const runRef = useRef(run)
  useLayoutEffect(() => {
    runRef.current = run
  })

  useEffect(() => {
    let peekTimer: ReturnType<typeof setTimeout> | null = null
    const stopPeek = () => {
      if (peekTimer) clearTimeout(peekTimer)
      peekTimer = null
      setPeek(false)
    }
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing) return
      const modKey = mac ? e.key === 'Meta' : e.key === 'Control'
      if (modKey) {
        if (!e.repeat && !peekTimer)
          peekTimer = setTimeout(() => setPeek(true), PEEK_MS)
        return
      }
      stopPeek()
      if (e.defaultPrevented) return
      const typing = isTyping(e.target)
      if (!typing) setKeyboard(true)
      const command = commandFor(e, mac)
      if (!command) return
      const id = command.id as CommandId
      // In a field only the palette and help chords (never a plain key).
      if (
        typing &&
        !(id === 'app.palette' || (id === 'app.help' && e.key !== '?'))
      )
        return
      // A sheet or dialog has the keyboard: only the palette toggles.
      if (modalOpen() && id !== 'app.palette') return
      if (runRef.current(id, e)) e.preventDefault()
    }
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.key === 'Meta' || e.key === 'Control') stopPeek()
    }
    window.addEventListener('keydown', onKeyDown)
    window.addEventListener('keyup', onKeyUp)
    window.addEventListener('blur', stopPeek)
    return () => {
      stopPeek()
      window.removeEventListener('keydown', onKeyDown)
      window.removeEventListener('keyup', onKeyUp)
      window.removeEventListener('blur', stopPeek)
    }
  }, [mac])

  // Hints only for a pointer and keyboard (never on a phone).
  useEffect(() => {
    const fine = window.matchMedia?.('(any-pointer: fine)').matches ?? false
    const show = (hintsOn || peek) && (fine || keyboard)
    const root = document.documentElement
    if (show) root.setAttribute('data-key-hints', '')
    else root.removeAttribute('data-key-hints')
    return () => {
      root.removeAttribute('data-key-hints')
    }
  }, [hintsOn, peek, keyboard])

  const api = useMemo<KeyboardApi>(
    () => ({
      register: (id, ref) => {
        const stack = handlers.current.get(id) ?? []
        stack.push(ref)
        handlers.current.set(id, stack)
        return () => {
          const s = handlers.current.get(id) ?? []
          handlers.current.set(
            id,
            s.filter((r) => r !== ref),
          )
        }
      },
      setItems: (owner, items) => {
        if (items.length === 0) paletteItems.current.delete(owner)
        else paletteItems.current.set(owner, items)
      },
      items: () => [...paletteItems.current.values()].flat(),
      run: (id) => runRef.current(id, null),
      openPalette: () => setPalette(true),
      openHelp: () => setHelp(true),
      mac,
    }),
    [mac],
  )

  return (
    <KeyboardContext value={api}>
      {children}
      {palette && (
        <Palette
          items={api.items()}
          mac={mac}
          onRun={(id) => runRef.current(id, null)}
          onClose={() => setPalette(false)}
        />
      )}
      {help && <ShortcutsHelp mac={mac} onClose={() => setHelp(false)} />}
    </KeyboardContext>
  )
}

export function useKeyboard(): KeyboardApi | null {
  return use(KeyboardContext)
}

/**
 * A screen's handler for a command while `enabled`: it shadows the
 * built-in (and any earlier screen's) until it returns false.
 */
export function useCommand(id: CommandId, run: Run, enabled = true): void {
  const api = useKeyboard()
  const ref = useRef(run)
  useLayoutEffect(() => {
    ref.current = run
  })
  useEffect(() => {
    if (!api || !enabled) return
    return api.register(id, ref)
  }, [api, id, enabled])
}

/** What a screen offers the palette while it's showing (games, teams…). */
export function usePaletteItems(
  owner: string,
  items: ReadonlyArray<PaletteItem>,
): void {
  const api = useKeyboard()
  useEffect(() => {
    if (!api) return
    api.setItems(owner, items)
    return () => api.setItems(owner, [])
  }, [api, owner, items])
}

/**
 * A command's key as a keycap on its button, laid over the corner so it
 * never moves the layout; shown while hints are (the setting, or holding
 * ⌘/Ctrl). The button needs `relative`.
 */
export function KeyHint({
  command,
  className,
}: {
  command: CommandId
  className?: string
}) {
  const api = useKeyboard()
  const chord = commandById(command).keys.at(0)
  if (!chord) return null
  return (
    <kbd
      aria-hidden="true"
      data-key-hint={command}
      className={cn(
        'pointer-events-none absolute -top-2 -right-1.5 z-10 hidden h-4 min-w-4 items-center justify-center rounded-[5px] border border-border bg-surface px-1 font-label text-[10px] leading-none font-bold text-foreground normal-case shadow-[0_1px_0_var(--key-shade)] [:root[data-key-hints]_&]:inline-flex',
        className,
      )}
    >
      {chordLabel(chord, api?.mac ?? true)}
    </kbd>
  )
}

/** For a button's `aria-keyshortcuts`: every key its command has. */
export function useAriaShortcuts(command: CommandId): string {
  const api = useKeyboard()
  const mac = api?.mac ?? true
  return commandById(command)
    .keys.map((k) => ariaShortcut(k, mac))
    .join(' ')
}

/**
 * When `open` turns false, the keyboard goes back to what had it when it
 * turned true (the tile, card or button that opened a pane), if focus
 * was lost with what closed (it's on the page's body, or gone).
 */
export function useFocusReturn(open: boolean): void {
  const opener = useRef<HTMLElement | null>(null)
  const lastPointer = useRef<HTMLElement | null>(null)
  const was = useRef(open)
  // Safari doesn't focus a button on click: remember what was clicked.
  useEffect(() => {
    const onDown = (e: PointerEvent) => {
      const t = e.target as HTMLElement | null
      lastPointer.current =
        t?.closest<HTMLElement>('button,a[href],[tabindex]') ?? null
    }
    window.addEventListener('pointerdown', onDown, true)
    return () => window.removeEventListener('pointerdown', onDown, true)
  }, [])
  useLayoutEffect(() => {
    if (open && !was.current) {
      const active = document.activeElement as HTMLElement | null
      opener.current =
        active && active !== document.body ? active : lastPointer.current
    } else if (!open && was.current) {
      const target = opener.current
      opener.current = null
      const active = document.activeElement
      const lost = !active || active === document.body || !active.isConnected
      if (target?.isConnected && lost) target.focus({ preventScroll: true })
    }
    was.current = open
  }, [open])
}
