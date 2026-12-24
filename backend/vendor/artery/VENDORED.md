# Vendored: Artery

- Source: https://github.com/matthewp/artery, commit 8a5ca16 (2026-12-23), MIT (LICENSE).
- `artery/`, `artery_host/`: unchanged copies of the framework packages.
- `js/shim.upstream.mjs`: the upstream JS shim, unchanged.
- `js/shim.mjs`: our fork of it. Every change is marked `// SPORTSLINE:` (the clock, entropy and
  log imports; outgoing fetch with the write guard; D1 transactions as batches; Durable Object
  storage in the JavaScript classes' format; the cron handler; parity-only alarm hooks, inert
  unless their vars are set).
