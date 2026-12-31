/**
 * The front door: Sportsline is for signed-in Viewers, so a visitor sees
 * this and nothing else. Signal's product page, in the visitor's own
 * theme: a compact headline and one key in (Continue with Google), below
 * the show itself, a tilted floor where key plays land with weight
 * (HeroStage). Then what's covered, the three tabs in the navigation's
 * order, the Mac app, and three steps. Motion stops for reduced-motion
 * settings.
 *
 * The plays are illustrative: real Teams, no real players or quotes.
 */

import { HeroStage } from './HeroStage'
import type { IconName } from '@/components/layout/NavIcon'
import { LegalLinks } from '@/components/layout/LegalLinks'
import { signInWithGoogle } from '@/lib/auth/client'
import { NavGlyph } from '@/components/layout/NavIcon'
import { ThemeButton } from '@/components/layout/ThemeButton'
import { Mark, Wordmark } from '@/components/signal/Logo'
import { SectionLabel } from '@/components/signal/Section'
import { cn } from '@/lib/utils'

/** The Mac app's latest stable build (native/README.md, "Updates"). */
export const MAC_APP_URL =
  'https://github.com/blazewalker59/sportsline/releases/latest'

const LEAGUES = [
  'MLB',
  'NBA',
  'NFL',
  'NHL',
  'College football',
  'College basketball',
]

const TICKER = [
  'KC 24 · DEN 20 · Q4',
  'NY 98 · BOS 100 · Q4',
  'VAN 2 · EDM 3 · 3rd',
  'SD 3 · LAD 5 · Final',
  'CHI 20 · GB 17 · Q4',
  'DUKE 71 · UNC 70 · 2nd',
  'NYY 3 · HOU 2 · T6',
  'LAL 111 · GS 113 · Final',
]

/** The three tabs, in the navigation's order. */
const TABS: ReadonlyArray<{
  icon: IconName
  label: string
  text: string
}> = [
  {
    icon: 'all',
    label: 'Games',
    text: 'Every league, live. Narrow it to the teams and players you follow.',
  },
  {
    icon: 'predictions',
    label: 'Predictions',
    text: 'Your Kalshi positions moving with the game, leg by leg.',
  },
  {
    icon: 'fantasy',
    label: 'Fantasy',
    text: 'ESPN and Sleeper matchups, starter by starter.',
  },
]

const STEPS = [
  { title: 'Sign in with Google', text: 'One tap. No password to make up.' },
  {
    title: 'Follow and connect',
    text: 'Pick teams and players. Connect Kalshi, ESPN or Sleeper if you play.',
  },
  {
    title: 'Watch it land',
    text: 'Every play arrives as it happens, tagged with what it means for you.',
  },
]

/** A key's cap, in the label face (styles.css `.key`). */
const KEY =
  'key inline-flex items-center justify-center gap-2 rounded-control font-bold uppercase'

/** Why a sign-in came back without one, in words (docs/adr/0023). */
function whyNot(error: string): { title: string; text: string } | null {
  if (error === 'not_invited')
    return {
      title: 'You’re not on the list yet',
      text: 'Sportsline is just for friends right now. Ask whoever told you about it to add the Google email you signed in with, then try again.',
    }
  // Not an error, but said in the same place (components/account).
  if (error === 'account_deleted')
    return {
      title: 'Your account is deleted',
      text: 'Nothing changed at Kalshi, ESPN or Sleeper.',
    }
  // They closed Google's page: nothing to explain.
  if (error === 'access_denied') return null
  return { title: 'That sign-in didn’t finish', text: 'Try it again.' }
}

/** `signInError`: what `/?error=` said, on the way back from Google. */
export function Landing({ signInError }: { signInError?: string }) {
  const why = signInError ? whyNot(signInError) : null
  return (
    <div className="landing flex min-h-dvh flex-col overflow-x-clip bg-background text-foreground">
      <header className="mx-auto flex w-full max-w-6xl items-center gap-3 px-5 pt-[max(env(safe-area-inset-top),1.25rem)]">
        <span className="text-[1.375rem]">
          <span className="sr-only">Sportsline</span>
          <Wordmark aria-hidden />
        </span>
        <span className="flex-1" />
        <a
          href={MAC_APP_URL}
          className="hidden text-3xs text-muted uppercase underline-offset-4 hover:text-foreground hover:underline md:inline"
        >
          Mac app
        </a>
        <ThemeButton />
        <button
          type="button"
          onClick={signInWithGoogle}
          className={cn(KEY, 'hidden h-10 px-4 text-3xs sm:inline-flex')}
        >
          Sign in
        </button>
      </header>

      <main className="flex flex-1 flex-col">
        <section>
          {why && (
            <div className="mx-auto max-w-xl px-5 pt-5">
              <div
                role="alert"
                className="rounded-card border border-border bg-surface px-4 py-3"
              >
                <p className="font-semibold">{why.title}</p>
                <p className="mt-0.5 text-sm text-muted">{why.text}</p>
              </div>
            </div>
          )}
          <HeroStage />
          <div className="mx-auto flex max-w-6xl flex-col items-center justify-between gap-4 px-5 py-4 text-center lg:flex-row lg:text-left">
            <div>
              <h1 className="text-[clamp(1.2rem,5.7vw,2rem)] leading-tight font-extrabold tracking-tight">
                Every play that matters,{' '}
                <span className="font-dots font-black">
                  live<span className="text-signal">.</span>
                </span>
              </h1>
              <p className="mt-1 text-sm text-muted">
                Live play-by-play for your teams, fantasy rosters and Kalshi
                positions.
              </p>
            </div>
            <div className="flex items-center gap-3">
              <CallToAction />
              <MacKey className="hidden sm:inline-flex" />
            </div>
          </div>
        </section>

        <section
          aria-label="Leagues"
          className="mx-auto w-full max-w-6xl px-5 pt-4"
        >
          <ul className="well flex flex-wrap items-center justify-center gap-x-5 gap-y-1.5 rounded-card px-4 py-3 text-3xs text-muted uppercase">
            {LEAGUES.map((l) => (
              <li key={l} className="flex items-center gap-2">
                <span
                  aria-hidden="true"
                  className="size-1.5 rounded-[2px] bg-foreground/40"
                />
                {l}
              </li>
            ))}
          </ul>
        </section>

        <section
          aria-labelledby="landing-tabs"
          className="mx-auto w-full max-w-6xl px-5 pt-14 md:pt-20"
        >
          <SectionLabel
            index="B1"
            title={<span id="landing-tabs">Three ways to watch</span>}
          >
            Same order, every screen
          </SectionLabel>
          <ul className="mt-3 grid gap-3 md:grid-cols-3">
            {TABS.map((t) => (
              <li
                key={t.label}
                className="flex flex-col gap-2.5 rounded-card border border-border bg-surface p-4"
              >
                <span className="flex items-center gap-2 text-3xs font-bold uppercase">
                  <span className="well flex size-7 items-center justify-center rounded-control">
                    <NavGlyph name={t.icon} className="size-4" />
                  </span>
                  {t.label}
                </span>
                <p className="text-[13px] leading-snug text-muted">{t.text}</p>
              </li>
            ))}
          </ul>
        </section>

        <section
          aria-labelledby="landing-mac"
          className="mx-auto w-full max-w-6xl px-5 pt-14 md:pt-20"
        >
          <SectionLabel
            index="B2"
            title={<span id="landing-mac">Sportsline for Mac</span>}
          >
            Native · free
          </SectionLabel>
          <div className="mt-3 flex flex-col items-start gap-4 rounded-card border border-border bg-surface p-5 md:flex-row md:items-center md:justify-between">
            <p className="max-w-xl text-[15px] leading-snug">
              The live Timeline, Predictions and Fantasy as a native macOS app.{' '}
              <span className="text-muted">
                Same account: sign in with Google and it picks up your follows.
                It keeps itself up to date.
              </span>
            </p>
            <MacKey />
          </div>
        </section>

        <section
          aria-labelledby="landing-steps"
          className="mx-auto w-full max-w-6xl px-5 pt-14 pb-14 md:pt-20"
        >
          <SectionLabel
            index="B3"
            title={<span id="landing-steps">Set up in a minute</span>}
          >
            Everything’s optional
          </SectionLabel>
          <ol className="mt-3 grid rounded-card border border-border bg-surface md:grid-cols-3">
            {STEPS.map((s, i) => (
              <li
                key={s.title}
                className="flex gap-4 border-border p-4 not-last:border-b md:not-last:border-r md:not-last:border-b-0"
              >
                <span className="pt-0.5 font-label text-3xs text-muted">
                  {String(i + 1).padStart(2, '0')}
                </span>
                <span>
                  <span className="block text-[15px] font-semibold">
                    {s.title}
                  </span>
                  <span className="mt-0.5 block text-[13px] leading-snug text-muted">
                    {s.text}
                  </span>
                </span>
              </li>
            ))}
          </ol>
          <div className="mt-10 flex flex-col items-center gap-3">
            <Mark className="h-8" />
            <CallToAction />
            <span className="text-3xs text-muted uppercase">
              Your connected accounts stay yours.
            </span>
          </div>
        </section>
      </main>

      <LegalLinks className="justify-center pb-3" />
      <footer
        aria-hidden="true"
        className="well overflow-hidden py-2.5 pb-[max(env(safe-area-inset-bottom),0.625rem)]"
      >
        <div className="landing-ticker flex w-max gap-8 text-3xs whitespace-nowrap text-muted uppercase tabular-nums">
          {[...TICKER, ...TICKER].map((t, i) => (
            <span key={i} className="flex items-center gap-2">
              <span
                className={cn('led size-1.5', t.endsWith('Final') && 'led-off')}
              />
              {t}
            </span>
          ))}
        </div>
      </footer>
    </div>
  )
}

function CallToAction() {
  return (
    <button
      type="button"
      onClick={signInWithGoogle}
      className={cn(KEY, 'key-ink h-12 px-5 text-2xs')}
    >
      <span className="flex size-6 items-center justify-center rounded-full bg-white">
        <GoogleMark />
      </span>
      Continue with Google
    </button>
  )
}

function MacKey({ className }: { className?: string }) {
  return (
    <a href={MAC_APP_URL} className={cn(KEY, 'h-12 px-4 text-2xs', className)}>
      <AppleMark />
      Get the Mac app
    </a>
  )
}

function AppleMark() {
  return (
    <svg width="14" height="16" viewBox="0 0 14 17" aria-hidden="true">
      <path
        fill="currentColor"
        d="M11.6 9c0-2.2 1.8-3.2 1.9-3.3-1-1.5-2.6-1.7-3.2-1.7-1.3-.1-2.6.8-3.3.8-.7 0-1.7-.8-2.9-.8C2.6 4.1 1.2 5 .4 6.4c-1.6 2.8-.4 6.9 1.2 9.1.8 1.1 1.7 2.3 2.8 2.3 1.1 0 1.6-.7 2.9-.7 1.4 0 1.7.7 2.9.7 1.2 0 2-1.1 2.7-2.2.9-1.3 1.2-2.5 1.3-2.6-.1 0-2.6-1-2.6-4zM9.4 2.6C10 1.9 10.4.9 10.3 0c-.9 0-1.9.6-2.5 1.3-.6.6-1.1 1.6-.9 2.6 1 .1 1.9-.5 2.5-1.3z"
      />
    </svg>
  )
}

function GoogleMark() {
  return (
    <svg width="16" height="16" viewBox="0 0 48 48" aria-hidden="true">
      <path
        fill="#FFC107"
        d="M43.6 20.5H42V20H24v8h11.3C33.7 32.7 29.2 36 24 36c-6.6 0-12-5.4-12-12s5.4-12 12-12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 12.9 4 4 12.9 4 24s8.9 20 20 20 20-8.9 20-20c0-1.3-.1-2.4-.4-3.5z"
      />
      <path
        fill="#FF3D00"
        d="m6.3 14.7 6.6 4.8C14.7 15.1 19 12 24 12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 16.3 4 9.7 8.3 6.3 14.7z"
      />
      <path
        fill="#4CAF50"
        d="M24 44c5.2 0 9.9-2 13.4-5.2l-6.2-5.2C29.2 35.1 26.7 36 24 36c-5.2 0-9.6-3.3-11.3-7.9l-6.5 5C9.5 39.6 16.2 44 24 44z"
      />
      <path
        fill="#1976D2"
        d="M43.6 20.5H42V20H24v8h11.3c-.8 2.2-2.2 4.2-4.1 5.6l6.2 5.2C37 39.2 44 34 44 24c0-1.3-.1-2.4-.4-3.5z"
      />
    </svg>
  )
}
