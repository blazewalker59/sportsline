/**
 * In place of the feed, for a Scope with nothing behind it yet: where to
 * set it up. The nav's three tabs are always there, so a tab is never a
 * dead end.
 */

import { Link } from '@tanstack/react-router'
import type { ScopeSetup } from './useTimelineScope'
import type { IconName } from '@/components/layout/NavIcon'
import { NavGlyph } from '@/components/layout/NavIcon'

const PROMPTS: Record<
  ScopeSetup,
  {
    icon: IconName
    title: string
    to: '/follows' | '/predictions' | '/fantasy'
    action: string
  }
> = {
  following: {
    icon: 'follows',
    title: 'Follow your teams',
    to: '/follows',
    action: 'Choose what to follow',
  },
  predictions: {
    icon: 'predictions',
    title: 'Connect Kalshi',
    to: '/predictions',
    action: 'Connect',
  },
  fantasy: {
    icon: 'fantasy',
    title: 'Connect your Fantasy leagues',
    to: '/fantasy',
    action: 'Connect',
  },
  'fantasy-matchups': {
    icon: 'fantasy',
    title: 'No Matchups right now',
    to: '/fantasy',
    action: 'Your Fantasy leagues',
  },
}

export function ScopePrompt({ setup }: { setup: ScopeSetup }) {
  const p = PROMPTS[setup]
  return (
    <section
      aria-labelledby="scope-prompt-title"
      data-scope-prompt={setup}
      className="flex flex-col items-center gap-3 rounded-card border border-border bg-surface px-6 py-8 text-center"
    >
      <span className="well flex size-12 items-center justify-center rounded-full">
        <NavGlyph name={p.icon} className="size-6" />
      </span>
      <h2 id="scope-prompt-title" className="text-base font-bold">
        {p.title}
      </h2>
      <Link
        to={p.to}
        className="key key-ink mt-1 inline-flex h-11 items-center rounded-control px-5 text-3xs font-bold uppercase"
      >
        {p.action}
      </Link>
    </section>
  )
}
