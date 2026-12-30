import {
  HeadContent,
  Outlet,
  Scripts,
  createRootRouteWithContext,
  useRouterState,
} from '@tanstack/react-router'

import { useEffect, useState } from 'react'

import appCss from '../styles.css?url'
import interLatin from '../fonts/inter-latin.woff2?url'
import monoLatin from '../fonts/space-mono-400-latin.woff2?url'
import dotsLatin from '../fonts/doto-latin.woff2?url'
import { THEME_BOOT, THEME_COLOR_BOOT } from '../lib/theme'

import type { QueryClient } from '@tanstack/react-query'
import { PlayerSheetProvider } from '@/components/players/PlayerSheetProvider'
import { AppShell } from '@/components/layout/AppNav'
import { Mark } from '@/components/signal/Logo'
import { Landing } from '@/components/landing/LazyLanding'
import { WhoHasPopup } from '@/components/fantasy/LazyWhoHas'
import { KeyboardProvider } from '@/components/keys/Keyboard'
import { useViewer } from '@/lib/viewer/useViewer'
import { ensureViewer } from '@/lib/viewer/queries'
import { sendClientError, useClientErrors } from '@/lib/ops/useClientErrors'
import { isStaleBuild, reloadForNewBuild } from '@/lib/ops/staleBuild'
import { requestTimeZone } from '@/lib/time/requestTimeZone'
import { TimeZoneProvider } from '@/lib/time/useTimeZone'

interface MyRouterContext {
  queryClient: QueryClient
}

export const Route = createRootRouteWithContext<MyRouterContext>()({
  // The session first, so the server renders the app (or the Landing) rather
  // than a splash, and every loader below knows who's asking. The Viewer's
  // time zone too, from their tz cookie, so the server renders their times.
  beforeLoad: async ({ context }) => ({
    viewerState: await ensureViewer(context.queryClient),
    timeZone: requestTimeZone(),
  }),
  head: () => ({
    meta: [
      { charSet: 'utf-8' },
      {
        name: 'viewport',
        content: 'width=device-width, initial-scale=1, viewport-fit=cover',
      },
      { title: 'Sportsline' },
      { name: 'theme-color', content: '#e9e8e3' },
      { name: 'apple-mobile-web-app-capable', content: 'yes' },
      {
        name: 'apple-mobile-web-app-status-bar-style',
        // Lay the installed app out below the status bar: anything drawn
        // under it gets iOS's scroll-edge blur. The bar takes theme-color.
        content: 'default',
      },
      { name: 'apple-mobile-web-app-title', content: 'Sportsline' },
      { name: 'mobile-web-app-capable', content: 'yes' },
      {
        name: 'description',
        content:
          'Live play-by-play across MLB, NBA, NFL, NHL, and college football, with Predictions, Fantasy, and Agents.',
      },
      // The share card: the Landing's hero, key plays landing on the floor
      // (public/og.png, a still of HeroStage at 1200×630).
      { property: 'og:type', content: 'website' },
      { property: 'og:site_name', content: 'Sportsline' },
      {
        property: 'og:title',
        content: 'Sportsline · Every play that matters, live.',
      },
      {
        property: 'og:description',
        content:
          'Live play-by-play across MLB, NBA, NFL, NHL and college, with your Kalshi predictions and fantasy matchups riding on every one.',
      },
      { property: 'og:image', content: 'https://sportsline.dev/og.png' },
      { property: 'og:image:width', content: '1200' },
      { property: 'og:image:height', content: '630' },
      {
        property: 'og:image:alt',
        content:
          'Sportsline: key plays from MLB, NBA and NHL games standing on a floor that runs back to the horizon, a walk-off front and center.',
      },
      { name: 'twitter:card', content: 'summary_large_image' },
    ],
    links: [
      // Signal's three faces: words, labels and the dot numerals.
      ...[interLatin, monoLatin, dotsLatin].map((href) => ({
        rel: 'preload',
        href,
        as: 'font',
        type: 'font/woff2',
        crossOrigin: 'anonymous' as const,
      })),
      { rel: 'stylesheet', href: appCss },
      { rel: 'manifest', href: '/manifest.json' },
      { rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' },
      { rel: 'apple-touch-icon', href: '/apple-touch-icon.png' },
    ],
  }),
  shellComponent: RootDocument,
  component: Root,
  errorComponent: Crashed,
  notFoundComponent: () => (
    <p className="p-8 text-center text-muted">Page not found.</p>
  ),
})

/** Times read in the Viewer's zone, the same through hydration (useTimeZone). */
function Root() {
  const { timeZone } = Route.useRouteContext()
  return (
    <TimeZoneProvider zone={timeZone}>
      <Gate />
    </TimeZoneProvider>
  )
}

/**
 * Sportsline is for signed-in Viewers: a visitor sees the Landing, a
 * Viewer the app, with its navigation (AppShell; never on the Landing or
 * the Splash), where a Player opens as a sheet over any screen, and a
 * Who Has? encounter may pop up as it opens. Local
 * preview pages (/zz-dev…) skip the gate in development.
 */
function Gate() {
  const viewer = useViewer()
  useClientErrors(Boolean(viewer.data?.viewer))
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const search = useRouterState({ select: (s) => s.location.searchStr })
  if (import.meta.env.DEV && pathname.startsWith('/zz-dev')) return <Outlet />
  if (viewer.isPending) return <Splash />
  if (!viewer.data?.viewer)
    return (
      <Landing
        signInError={new URLSearchParams(search).get('error') ?? undefined}
      />
    )
  return (
    <PlayerSheetProvider>
      <KeyboardProvider>
        <AppShell>
          <Outlet />
        </AppShell>
        <WhoHasPopup />
      </KeyboardProvider>
    </PlayerSheetProvider>
  )
}

/** A screen threw: say so, report it, offer a way back. */
function Crashed({ error }: { error: unknown }) {
  useEffect(() => {
    // A tab left open across a deploy: reload into the new build.
    if (isStaleBuild(error) && reloadForNewBuild()) return
    sendClientError(error, 'render')
  }, [error])
  return (
    <div className="flex min-h-dvh flex-col items-center justify-center gap-3 bg-background px-6 text-center">
      <span className="flex items-center gap-2 text-3xs text-muted uppercase">
        <span className="led led-off" aria-hidden="true" />
        Fault
      </span>
      <p className="text-lg font-bold">Something went wrong</p>
      <p className="max-w-sm text-sm text-muted">
        It’s been reported. Reloading usually gets you going again.
      </p>
      <button
        type="button"
        onClick={() => window.location.reload()}
        className="key key-ink mt-1 min-h-11 rounded-control px-5 text-3xs font-bold uppercase"
      >
        Reload
      </button>
    </div>
  )
}

/** While the session is checked: the wordmark, nothing to flash. */
function Splash() {
  return (
    <div className="flex min-h-dvh items-center justify-center bg-background">
      <Mark title="Sportsline" className="h-11 motion-safe:animate-pulse" />
    </div>
  )
}

/**
 * Router and query inspectors. Loaded only in dev: the dynamic import sits
 * behind `import.meta.env.DEV`, which the production build replaces with
 * `false`, so the panels (and their nested seroval) stay out of the bundle.
 */
function Devtools() {
  const [node, setNode] = useState<React.ReactNode>(null)
  useEffect(() => {
    let cancelled = false
    void Promise.all([
      import('@tanstack/react-devtools'),
      import('@tanstack/react-router-devtools'),
      import('../integrations/tanstack-query/devtools'),
    ]).then(([devtools, routerDevtools, queryDevtools]) => {
      if (cancelled) return
      setNode(
        <devtools.TanStackDevtools
          config={{ position: 'bottom-right' }}
          plugins={[
            {
              name: 'Tanstack Router',
              render: <routerDevtools.TanStackRouterDevtoolsPanel />,
            },
            queryDevtools.default,
          ]}
        />,
      )
    })
    return () => {
      cancelled = true
    }
  }, [])
  return node
}

function RootDocument({ children }: { children: React.ReactNode }) {
  return (
    // The boot script sets the theme class before hydration, so the
    // server-rendered class differs by design.
    <html lang="en" suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: THEME_BOOT }} />
        <HeadContent />
        <script dangerouslySetInnerHTML={{ __html: THEME_COLOR_BOOT }} />
      </head>
      <body>
        {children}
        {import.meta.env.DEV ? <Devtools /> : null}
        <Scripts />
      </body>
    </html>
  )
}
