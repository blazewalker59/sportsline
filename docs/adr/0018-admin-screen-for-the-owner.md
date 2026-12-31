# An admin screen for the owner: usage, never what anyone holds

The health page (docs/adr/0005) said whether Sportsline was working, not who was using it. `/admin` now answers both, on the web only and for one person: how many accounts there are and whose, when each joined and was last seen, on which clients, what each has connected, whether Alerts are on, and the health page's jobs and errors. It's view only, but for the sign-up list (docs/adr/0023).

**Usage, not contents.** The people in it are people the owner knows. So a read names the columns it needs (`src/lib/ops/usage.ts`) and nothing else leaves the server: no Predictions, stakes, balances, Fantasy leagues, Follows, keys, tokens, device names, addresses or user agents, and times only as calendar days. Errors are a way in by the side door (Kalshi's words quote a ticker, a failed query lists its values, a browser's report says which page), so they're cut to their shape (`src/lib/ops/redact.ts`) before anything is logged, stored or pushed, and the whole error is written nowhere. For the same reason Cloudflare keeps no line per request and no traces (`observability` in wrangler.jsonc): addresses name markets and leagues. Jobs run for a Viewer are summed by task, not listed by Viewer.

**Only what was already recorded.** No table or column was added. That leaves gaps, and the screen shows the honest edge of what's known:

- The web's day comes from its session, which Better Auth renews at most once a day, so it can be a day behind. An app's sign-in goes through a browser and leaves a session of its own, which isn't counted as using the web.
- A signed-out or expired session may be gone, and with it that visit.
- An Agent runs by itself, so its last use has its own column and never counts as its owner being seen.
- Only each account's latest day is known, so activity over time can't be drawn; sign-ups can.
- Alerts refused by a push service are recorded, Alerts sent aren't.

**Who gets in.** A session whose user has a verified email in `ADMIN_EMAILS` (`src/lib/ops/owner.ts`), read from D1 rather than the five-minute cookie cache. Each server function checks it for itself (`ownerMiddleware`). Anyone else gets a 404: the page answers byte for byte as an unknown address does (`hideAdmin`, `src/server.ts`), and a server function says only that it wasn't found. API tokens are never looked at, there's no `/api/v1` route, and `/me` no longer says `isAdmin`. Answers are `no-store` and `noindex`.

## Considered Options

- **A secret address, or Cloudflare Access in front.** The first is no check at all; the second is a second sign-in and settings outside the repo, for one reader.
- **Counting activity a day at a time** (Viewer, client, day). The smallest thing that would show activity over time. It's new tracking of people, so it's the owner's decision, not part of this.

## Consequences

- The address `/admin` and the screen's code (labels, no data) are in the public bundle, as every route's are; the repo is public too.
- A page of accounts costs the page's rows, by index. The totals read each account's row, sessions, Read Marker and tokens, once a visit.
- Debugging from the screen alone is harder than it was: a browser error no longer says which page.
