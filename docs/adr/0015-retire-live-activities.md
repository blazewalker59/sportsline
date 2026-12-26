# Retire Live Activities

_Supersedes ADR 0014. Superseded for the iPhone app by ADR 0017; Hark stays gone._

The owner decided to stop driving an iPhone Live Activity through Hark. It served one person, needed a third-party webhook as a Worker secret, and carried the most delicate pacing and retry logic in the app (ADR 0014's "Hark's answers" and "Delivery, not just acceptance"). Alerts (Web Push) stay as the way Sportsline reaches a phone.

## Decision

Remove the feature end to end, in one change:

- **The Durable Object.** The `LiveActivity` class, its `LIVE_ACTIVITY` binding (top level and `env.production`) and its export from `src/server.ts` go. Migration tag `v5` lists it in `deleted_classes`, so Cloudflare deletes every instance and its storage (the card's state and pacing timestamps; nothing else lived there). Cloudflare applies a `deleted_classes` migration only on a full deploy (`wrangler deploy`), never a gradual one (`wrangler versions upload` / `versions deploy`); the pipeline's `deploy:dist` is a full deploy.
- **The live pipeline.** LiveGame no longer keeps watchers (`watchActivity`) or sends a `GameSignal` after a poll. The Scheduler's sweep no longer restarts Live Activities left on.
- **The API and web app.** `GET`/`POST /api/v1/live-activity` and `POST /api/v1/live-activity/test` are gone (now 404s), with their JSON Schemas in `api/schema/`. So are the three server functions (`getLiveActivity`, `setLiveActivity`, `sendLiveActivityTest`), the `/live-activity` settings page, its account-menu entry and icon, the Hark client, `scripts/hark-smoke.ts` and their tests. The Mac app never called these endpoints, so it doesn't change.
- **The secret.** `HARK_WEBHOOK_URL` leaves `CloudflareEnv` and `.env.example`; the Worker secret itself is deleted after the deploy (`wrangler secret delete HARK_WEBHOOK_URL --env production`).

**The settings table stays, unread, for now.** `live_activity_settings` (migration 0040) keeps its schema entry and rows: nothing reads or writes it. The deploy applies D1 migrations before it uploads the Worker, so a migration dropping the table in this same change would leave the Worker still running (the Scheduler's sweep, each LiveActivity's alarm) querying a table that's gone, for the minute between the two or for as long as a failed deploy left it there. A later migration can drop it once this deploy is live. It holds one row at most: the owner's mode, pin and style.

## Consequences

- A card on the phone when the class is deleted isn't ended by Sportsline; iOS takes it down when it expires (at most eight hours after its start), or the owner dismisses it.
- LiveGames that had a watcher keep a small `activityWatchers` key in their storage that nothing reads any more; it's left alone rather than adding cleanup code for a few bytes.
- Bringing Live Activities back would mean a new class name or migration tag, since `LiveActivity`'s storage is gone; ADR 0014 records the design.
