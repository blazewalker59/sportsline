# One API for web and native: shared handlers, a versioned JSON transport

An experimental native macOS client (Rust, the Rune UI framework) should show the same live Timeline and Games as the web app, from the same server code. The web app reads through TanStack Start server functions: private RPC, cookie-only, with ids the compiler makes up, so nothing outside the app can call them. We keep them, and put each read in a plain function of `(ViewerContext, validated input)` that both transports call: the server function for the web, and a route under `/api/v1` for everyone else. One handler, one zod input schema, two thin wrappers.

The first slice is what a client needs to show the Timeline and a Game: `GET /api/v1/me` (who am I, Follows, League order), `/timeline` (a Sports Day's page for a Follow param, with the `before` cursor), `/games` (a day's scoreboards) and `/games/:gameId` (Game Detail). The handlers live beside their server functions (`src/lib/timeline/read.ts`, `src/lib/games/read.ts`, `src/lib/viewer/read.ts`); the transport is `src/lib/api/v1.ts`. Endpoints, auth and the `/live` protocol are in docs/api-v1.md.

## Auth

A native client sends an API token as `Authorization: Bearer sl_…` on `/api/v1` and on the `/live` upgrade; the web app's session cookie keeps working on both. A request with an Authorization header is judged by it alone: a bad or revoked token is a 401, never a fall back to a cookie. A token's `/api/v1` requests count against the same 60 a minute as its `/mcp` ones; the session isn't limited, as server functions aren't. `/live` isn't counted.

## Native sign-in

The first slice had the Viewer paste an Agent's token into the app. Now the app signs in through the browser (`src/lib/native/connect.ts`, contract in docs/api-v1.md): a loopback flow in the shape of RFC 8252. The app listens on `127.0.0.1:<port>` and opens `GET /native/connect?redirect=http://127.0.0.1:<port>/callback&state=…`. We check the redirect strictly (loopback host, explicit port, path `/callback`, nothing else), keep the request in an HMAC-signed HttpOnly cookie, and send the browser straight into Better Auth's Google sign-in with Google's account chooser forced (`prompt=select_account`; the web app's own sign-in is unchanged). Better Auth returns to `/native/connect/complete`, which mints a token for that session's Viewer (the same Viewer the web has for the Google account, so their Kalshi and Fantasy links come along) and 302s to `<redirect>?token=sl_…&state=…`.

**Device tokens.** `api_tokens` gains a `kind` (migration 0037): `agent`, made on the Agents page, and `device`, made only by this flow. A device token is always `read`, works on `/api/v1` and `/live`, and is refused by `/mcp`; the Agents page lists device tokens apart, as "Mac apps", with the same Revoke. They have their own allowance (10, the least recently used signed out past it) so a Viewer's Agents and Macs don't crowd each other out. Agents' tokens keep working on `/api/v1` as before.

**No consent page.** It should feel like the web's sign-in, so there's no "Allow Sportsline for Mac?" step: choosing a Google account is the consent. What a consent page would have guarded against is someone else starting the flow, sending the Viewer's browser to `/native/connect` with a `redirect` of their choosing. The redirect can only be the Viewer's own machine, so only a program already listening there can receive the token. The account chooser makes every sign-in an action the Viewer takes and sees. And a pending request is good for 5 minutes, completes once (its id becomes the token's id, so a second complete finds it taken), and only with a session created after it began, never one already sitting in the browser. What's left: local malware that can bind a loopback port and get the Viewer to pick their account within those minutes gets a read-only token. It shows on the Agents page and can be revoked there. We accept that; it's the trade every loopback OAuth client makes.

**Token in the redirect.** The token itself rides in the loopback URL, not a short-lived code exchanged with PKCE. Over plain http to 127.0.0.1 it never leaves the machine, and the browser sends no Referer from https to http. A code plus PKCE (or Better Auth's OAuth provider plugin, which would also serve claude.ai-style connectors, docs/adr/0007) is the upgrade if the token should stay out of browser history.

## Predictions and Fantasy

`GET /api/v1/predictions` (+ `/record`), `/fantasy` and `/fantasy/{leagueId}` serve the main views of the Predictions and Fantasy screens, from `src/lib/kalshi/read.ts` and `src/lib/fantasy/read.ts`. These are the same plain-function extraction as the Timeline, with the server functions as one-line wrappers and tests holding web and API output equal. They read only what's stored: no request reaches Kalshi, ESPN or Sleeper. They're read-only by rule. Cash-out (docs/adr/0012), Agent trades (0008), roster moves (0010) and linking a Kalshi key (0003), ESPN cookies (0004) or Sleeper all stay in the web app, behind its session. An unlinked account answers `linked: false` so the native app can say "link this in the web app". Moving money or an external account from native would need its own decision: a write path with CSRF and confirmation, and probably a token scope beyond `read`.

## Contracts

`src/lib/api/schemas.ts` describes each v1 answer and the `/live` frame in zod. The web app's TypeScript types stay the source of truth: a type-level check there fails the typecheck when a schema and its type drift. `bun scripts/export-api-schema.ts` writes them, with the handlers' input schemas, as JSON Schema to `api/schema/`, for the Rust client's serde types; a test fails while those files are stale. Answers may gain fields within v1, so the schemas don't forbid unknown ones and clients must ignore them; removing or retyping a field is a v2.

## Considered Options

- **Call the server functions from native.** Their URLs are compiler-made ids and their wire format is Start's serializer: not a contract anyone outside the app should hold.
- **Move the web app onto `/api/v1` too.** One transport, but it gives up server functions' typed calls, SSR prefetch and the serialization of `UserError`, for nothing the web needs. Maybe later, if keeping two wrappers costs more than it saves.
- **Derive the TypeScript types from the zod schemas.** One definition instead of two plus a check, but it rewrites types every screen imports; the check gives the same guarantee for a slice this size.
- **OpenAPI or tRPC.** More machinery than four GET routes need; JSON Schema per answer is what a Rust generator (typify, quicktype) takes.
- **Validate every answer at runtime.** Parsing a 100-item page on every request costs Worker CPU for a guarantee the typecheck and tests already give.

## Consequences

- A read the native client needs moves into a `read.ts` handler first; its server function becomes a one-line wrapper. Writes (Follows, Read Marker, Reactions) aren't in v1 yet and will need the same move, plus a CSRF answer for cookie-authenticated non-GETs (today the token is the only credential native sends, so a same-site check on cookie POSTs would do).
- The `follows` param is the web app's own encoding (`league:nfl,team:tm_x`), and a Scope is turned into Follows on the client (`scopeFollows`, src/lib/model/scope.ts). A native client has to repeat that logic, or a later endpoint takes a Scope name instead.
- `/me` carries web preferences (`priceDisplay`, `firstRunDone`, `isAdmin`) because it is the web's ViewerState; harmless, but the native client should ignore what it doesn't use.
- A leaked token now reads the Viewer's Timeline, Follows, Predictions and Fantasy leagues, not only Sharp picks. Device tokens are told apart from Agents' (`kind`), listed separately and revocable one by one; they can't reach `/mcp`, and an Agent's `trade` scope never applies to them.
