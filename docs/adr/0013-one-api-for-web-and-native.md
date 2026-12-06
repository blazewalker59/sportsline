# One API for web and native: shared handlers, a versioned JSON transport

An experimental native macOS client (Rust, the Rune UI framework) should show the same live Timeline and Games as the web app, from the same server code. The web app reads through TanStack Start server functions: private RPC, cookie-only, with ids the compiler makes up, so nothing outside the app can call them. We keep them, and put each read in a plain function of `(ViewerContext, validated input)` that both transports call: the server function for the web, and a route under `/api/v1` for everyone else. One handler, one zod input schema, two thin wrappers.

The first slice is what a client needs to show the Timeline and a Game: `GET /api/v1/me` (who am I, Follows, League order), `/timeline` (a Sports Day's page for a Follow param, with the `before` cursor), `/games` (a day's scoreboards) and `/games/:gameId` (Game Detail). The handlers live beside their server functions (`src/lib/timeline/read.ts`, `src/lib/games/read.ts`, `src/lib/viewer/read.ts`); the transport is `src/lib/api/v1.ts`. Endpoints, auth and the `/live` protocol are in docs/api-v1.md.

## Auth

A native client signs in with an API token, the one Agents use (docs/adr/0007): the Viewer makes one on the Agents page and pastes it into the app, which sends `Authorization: Bearer sl_…` on `/api/v1` and on the `/live` upgrade. The web app's session cookie keeps working on both. A request with an Authorization header is judged by it alone: a bad or revoked token is a 401, never a fall back to a cookie. A token's `/api/v1` requests count against the same 60 a minute as its `/mcp` ones; the session isn't limited, as server functions aren't. `/live` isn't counted.

A proper native sign-in later would be Google through the system browser, not a pasted secret: open `/api/auth/sign-in/social` in `ASWebAuthenticationSession`, return to a custom scheme or universal link, and hand the app a credential it keeps in the Keychain. Better Auth can carry that with its bearer plugin (the session token as `Authorization: Bearer`) or its OAuth provider plugin (an authorization-code + PKCE flow with refresh tokens, which would also serve claude.ai-style connectors, docs/adr/0007). It needs the callback allow-listed, a short-lived code instead of a token in the redirect URL, and `authenticate` (src/lib/api/auth.ts) taking that credential beside `sl_` tokens. Not built.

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
- A leaked token now reads the Viewer's Timeline and Follows, not only Sharp picks. Every token is still `read` (or `trade`); a `native` scope, or per-device tokens made by the sign-in flow above, would let a Viewer tell them apart.
