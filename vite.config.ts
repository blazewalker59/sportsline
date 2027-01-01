import { defineConfig } from 'vitest/config'
import tsconfigPaths from 'vite-tsconfig-paths'
import { devtools } from '@tanstack/devtools-vite'
import { tanstackStart } from '@tanstack/react-start/plugin/vite'
import viteReact from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import { cloudflare } from '@cloudflare/vite-plugin'

export default defineConfig(({ command }) => {
  const isTest = process.env.VITEST === 'true'
  // The devtools Vite plugin injects the inspector. Dev server only: a
  // production build must not carry it.
  const devtoolsPlugin = command === 'serve' && !isTest && devtools()

  return {
    // Under Vitest: its results cache (each file's last duration, so the
    // slowest start first) beside the module cache, which CI restores.
    ...(isTest ? { cacheDir: 'node_modules/.cache/vite' } : {}),
    define: {
      // Surfaced by `GET /health` as `version`. CI builds carry the deploying
      // commit; local builds report nothing.
      __SPORTSLINE_VERSION__: JSON.stringify(process.env.GITHUB_SHA ?? ''),
    },
    environments: {
      // The Worker. Its source maps sit beside each chunk in dist/server
      // (never dist/client, so they aren't served); the deploy's re-bundle
      // follows them and uploads one map to Cloudflare (wrangler.jsonc,
      // upload_source_maps). The plugin's default since 1.64; explicit, as
      // readable stack traces depend on it.
      ssr: {
        build: {
          sourcemap: true,
        },
      },
    },
    test: {
      globals: true,
      environment: 'node',
      include: ['src/__tests__/**/*.test.{ts,tsx}'],
      // `bun run test:sealed`: everybody's rows sealed (docs/adr/0028).
      setupFiles: process.env.SEALED_ROWS
        ? ['src/__tests__/helpers/sealEverything.ts']
        : [],
      // Every core and then some (the default leaves one idle): many tests
      // spend part of their time waiting on real timers.
      maxWorkers: '125%',
      // Bun reports `__esModule` on every ESM namespace, so Vitest's CJS
      // interop mistakes packages like zod for CJS and swaps in their
      // `default` (dropping `z`). Bun does its own CJS interop natively.
      deps: { interopDefault: !process.versions.bun },
      // Transformed modules persist between runs, under node_modules/.cache,
      // which CI restores with the other tool caches.
      experimental: {
        fsModuleCache: true,
        fsModuleCachePath: 'node_modules/.cache/vitest-modules',
      },
    },
    plugins: [
      tsconfigPaths(),
      devtoolsPlugin,
      // Cloudflare plugin conflicts with Vitest (sets resolve.external for SSR).
      !isTest && cloudflare({ viteEnvironment: { name: 'ssr' } }),
      tailwindcss(),
      tanstackStart(),
      viteReact(),
    ],
  }
})
