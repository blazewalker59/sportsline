import { Link } from '@tanstack/react-router'
import { useQueryClient } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import { ThemeButton } from './ThemeButton'
import { ICON_TONES, NavGlyph } from './NavIcon'
import type { IconName } from './NavIcon'
import { Wordmark } from '@/components/signal/Logo'
import { signIn, signOutClient } from '@/lib/auth/client'
import { VIEWER_KEY, useViewer } from '@/lib/viewer/useViewer'
import {
  HINTS_KEY,
  KeyHint,
  useAriaShortcuts,
  useKeyboard,
} from '@/components/keys/Keyboard'
import { useStoredValue } from '@/lib/useStoredValue'
import { cn } from '@/lib/utils'

/** Sticky top bar shared by every screen. `children` sits next to the wordmark. */
export function AppHeader({
  children,
  right,
  title,
  pinned = true,
}: {
  children?: React.ReactNode
  right?: React.ReactNode
  /** Replaces the wordmark (the Timeline shows its day here). */
  title?: React.ReactNode
  /** False when a parent pins a larger top section that includes this bar. */
  pinned?: boolean
}) {
  return (
    <header
      className={
        pinned
          ? 'sticky top-0 z-10 -mx-4 mb-3 bg-background px-4 pt-[max(env(safe-area-inset-top),0.75rem)] pb-3'
          : 'pt-[max(env(safe-area-inset-top),0.5rem)] pb-1'
      }
    >
      <div className="flex items-center gap-2">
        {title ?? (
          <Link to="/" className="text-[1.375rem]">
            <span className="sr-only">Sportsline</span>
            <Wordmark aria-hidden />
          </Link>
        )}
        {children}
        <div className="ml-auto flex items-center gap-1.5">
          {right}
          <ShortcutsKey />
          <ThemeButton />
          <AccountButton />
        </div>
      </div>
    </header>
  )
}

function AccountButton() {
  const { data, isPending } = useViewer()
  const queryClient = useQueryClient()
  const [open, setOpen] = useState(false)
  useEffect(() => {
    if (!open) return
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setOpen(false)
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [open])
  if (isPending) return <span className="size-10" />

  const viewer = data?.viewer
  if (!viewer) {
    return (
      <button
        type="button"
        onClick={() =>
          void signIn.social({ provider: 'google', callbackURL: '/' })
        }
        className="key inline-flex h-10 items-center rounded-control px-3.5 text-3xs font-bold uppercase"
      >
        Sign in
      </button>
    )
  }

  return (
    <div className="relative">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-label="Account"
        aria-expanded={open}
        className="key flex size-10 shrink-0 items-center justify-center rounded-full p-[3px] text-xs font-semibold"
      >
        {viewer.image ? (
          <img
            src={viewer.image}
            alt=""
            referrerPolicy="no-referrer"
            className="size-full rounded-full object-cover"
          />
        ) : (
          viewer.name.slice(0, 1)
        )}
      </button>
      {open && (
        <>
          {/* Tap anywhere else to close. */}
          <button
            type="button"
            aria-label="Close menu"
            onClick={() => setOpen(false)}
            className="fixed inset-0 z-40 cursor-default"
          />
          <nav
            aria-label="Account"
            className="panel animate-in fade-in slide-in-from-top-1 absolute right-0 z-50 mt-2.5 max-h-[calc(100dvh-4.5rem)] w-72 overflow-y-auto rounded-sheet border border-border bg-surface text-sm shadow-[inset_0_1px_0_var(--key-highlight),0_24px_48px_-20px_var(--key-shade)] duration-150"
          >
            <div className="flex items-center gap-3 px-4 pt-4 pb-3">
              <span className="well flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-full font-semibold text-muted">
                {viewer.image ? (
                  <img
                    src={viewer.image}
                    alt=""
                    referrerPolicy="no-referrer"
                    className="size-full object-cover"
                  />
                ) : (
                  viewer.name.slice(0, 1)
                )}
              </span>
              <span className="min-w-0">
                <span className="block truncate font-semibold">
                  {viewer.name}
                </span>
                <span className="block truncate font-label text-3xs text-muted">
                  {viewer.email}
                </span>
              </span>
            </div>
            {/*
              The main navigation's tabs are the Timeline's Scopes; the
              screens for managing what's behind them are here.
            */}
            <MenuGroup index="M1" title="Manage">
              <MenuItem
                to="/follows"
                icon="follows"
                label="Follows"
                hint="Teams, Players, your League row"
                onPick={() => setOpen(false)}
              />
              <MenuItem
                to="/predictions"
                icon="predictions"
                label="Predictions"
                hint="Record and Kalshi connection"
                onPick={() => setOpen(false)}
              />
              <MenuItem
                to="/fantasy"
                icon="fantasy"
                label="Fantasy"
                hint="Leagues and connections"
                onPick={() => setOpen(false)}
              />
            </MenuGroup>
            <MenuGroup index="M2" title="Your feed">
              <MenuItem
                to="/reactions"
                icon="reactions"
                label="Reactions"
                hint="Plays you reacted to"
                onPick={() => setOpen(false)}
              />
            </MenuGroup>
            <MenuGroup index="M3" title="Settings">
              <MenuItem
                to="/alerts"
                icon="alerts"
                label="Alerts"
                hint="What each feed notifies you about"
                onPick={() => setOpen(false)}
              />
              <MenuItem
                to="/agents"
                icon="agents"
                label="Agents"
                hint="Let an AI agent read your picks"
                onPick={() => setOpen(false)}
              />
              <KeyboardSetting />
              {data.isAdmin && (
                <MenuItem
                  to="/live-activity"
                  icon="liveActivity"
                  label="Live Activity"
                  hint="Your iPhone’s Lock Screen, through Hark"
                  onPick={() => setOpen(false)}
                />
              )}
              {data.isAdmin && (
                <MenuItem
                  to="/admin"
                  icon="health"
                  label="Health"
                  hint="Jobs, syncs and errors"
                  onPick={() => setOpen(false)}
                />
              )}
            </MenuGroup>
            <div className="px-3 pt-1 pb-3">
              <button
                type="button"
                onClick={() =>
                  void signOutClient().then(() => {
                    setOpen(false)
                    void queryClient.invalidateQueries({ queryKey: VIEWER_KEY })
                  })
                }
                className="key flex h-10 w-full items-center justify-center gap-2 rounded-control text-3xs font-bold uppercase"
              >
                <NavGlyph name="signOut" />
                Sign out
              </button>
            </div>
          </nav>
        </>
      )}
    </div>
  )
}

/**
 * The shortcuts help, from the header: only with a pointer and keyboard
 * (a desktop), where shortcuts mean anything.
 */
function ShortcutsKey() {
  const keyboard = useKeyboard()
  const shortcuts = useAriaShortcuts('app.help')
  if (!keyboard) return null
  return (
    <button
      type="button"
      onClick={() => keyboard.openHelp()}
      aria-label="Keyboard shortcuts"
      aria-keyshortcuts={shortcuts}
      title="Keyboard shortcuts"
      className="key relative hidden size-10 shrink-0 items-center justify-center rounded-full text-sm font-bold [@media(any-pointer:fine)]:inline-flex"
    >
      ?
      <KeyHint command="app.help" />
    </button>
  )
}

/**
 * Settings → Keyboard: show each button's shortcut on it, on this device
 * (as the board's layout is kept). Holding ⌘/Ctrl peeks at them anyway.
 */
function KeyboardSetting() {
  const [value, set] = useStoredValue(HINTS_KEY)
  const on = value === '1'
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      onClick={() => set(on ? null : '1')}
      className="hidden w-full items-center gap-3 rounded-control px-2 py-1.5 text-left hover:bg-background [@media(any-pointer:fine)]:flex"
    >
      <span className="flex size-8 shrink-0 items-center justify-center rounded-control bg-notice font-label text-xs font-bold text-muted">
        ⌘
      </span>
      <span className="min-w-0 flex-1">
        <span className="block font-medium">Keyboard</span>
        <span className="block truncate text-2xs text-muted">
          Show shortcuts on buttons
        </span>
      </span>
      <span
        aria-hidden="true"
        className={cn(
          'flex h-5 w-9 shrink-0 items-center rounded-full p-0.5 transition-colors',
          on ? 'justify-end bg-foreground' : 'well justify-start',
        )}
      >
        <span className="size-4 rounded-full bg-surface shadow-[0_1px_2px_var(--key-shade)]" />
      </span>
    </button>
  )
}

/** A run of the menu under a manual's label: index, name, hairline. */
function MenuGroup({
  index,
  title,
  children,
}: {
  index: string
  title: string
  children: React.ReactNode
}) {
  return (
    <div className="px-2 pb-2">
      <p className="flex items-center gap-2 px-2 pt-1 pb-1.5 text-3xs font-bold text-muted uppercase">
        <span
          aria-hidden="true"
          className="rounded-[5px] border border-border px-1.5 text-[10px] leading-4 font-normal"
        >
          {index}
        </span>
        {title}
        <span aria-hidden="true" className="h-px flex-1 bg-border" />
      </p>
      {children}
    </div>
  )
}

function MenuIcon({ name }: { name: IconName }) {
  return (
    <span
      className={cn(
        'flex size-8 shrink-0 items-center justify-center rounded-control',
        ICON_TONES[name],
      )}
    >
      <NavGlyph name={name} />
    </span>
  )
}

function MenuItem({
  to,
  icon,
  label,
  hint,
  onPick,
}: {
  to:
    | '/follows'
    | '/predictions'
    | '/fantasy'
    | '/reactions'
    | '/alerts'
    | '/agents'
    | '/live-activity'
    | '/admin'
  icon: IconName
  label: string
  hint: string
  onPick: () => void
}) {
  return (
    <Link
      to={to}
      onClick={onPick}
      className="flex items-center gap-3 rounded-control px-2 py-1.5 hover:bg-background"
      activeProps={{ className: 'well', 'aria-current': 'page' }}
    >
      <MenuIcon name={icon} />
      <span className="min-w-0 flex-1">
        <span className="block font-medium">{label}</span>
        <span className="block truncate text-2xs text-muted">{hint}</span>
      </span>
      <svg
        viewBox="0 0 24 24"
        aria-hidden="true"
        className="size-4 shrink-0 fill-none stroke-muted stroke-2"
      >
        <path d="m9 6 6 6-6 6" />
      </svg>
    </Link>
  )
}
