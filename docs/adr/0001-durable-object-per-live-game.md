# One Durable Object per live Game, pushing Plays over WebSocket

The Timeline should feel live (target: ~5–10s behind the Source), but every Source is pull-only and Cloudflare cron triggers fire at most once per minute. We run one Durable Object per live Game that polls its Source every ~5s via alarms, diffs the result against the Plays it has already seen, persists new and corrected Plays, and pushes them over hibernatable WebSockets to connected Viewers. A once-a-minute schedule sync only wakes Games as they go live.

## Considered Options

- **Cron → D1 → browser polling (~1 min).** Simplest, but feels like refreshing a box score, not a livestream.
- **Polling every 1–2s.** Source latency dominates anyway; faster polling only adds load on unofficial Sources.

## Consequences

- Plays are mutable: Sources revise them (scoring changes, reversed calls), so the pipeline carries updates and removals, not just appends.

## Fan-out

Game Durable Objects push new Plays, Revisions, Removals and Game Milestones to a single Live Hub Durable Object. Each browser holds one hibernatable WebSocket to the Hub, which filters by that Viewer's Follows. The Timeline backlog (today's Sports Day from the Read Marker) loads from D1 over HTTP; the Hub carries only what happens after connect and is a relay, never a store, so a restart loses nothing and clients refetch the gap. Per-Viewer DOs and direct browser-to-Game sockets were rejected as overkill and client-fragile respectively at friends scale; the Hub can later be sharded by League without changing clients.

## Scheduling

The once-a-minute schedule sync runs on a Scheduler Durable Object's own alarm, not a Cron Trigger. On 2026-10-02 the `* * * * *` Cron Trigger was registered and the script exposed a `scheduled` handler, yet Cloudflare never invoked it (zero scheduled invocations over 25+ minutes; a minimal probe Worker with the same cron also never fired), while other Workers' daily crons on the account ran normally. Rather than block on that, the Scheduler reschedules itself every minute and is started by the first request after a deploy (the CI smoke check hits `/health`). If Cron Triggers are revisited, verify one actually fires before moving the sync back.

Since 2026-11 a `*/5 * * * *` Cron Trigger runs a `scheduled` handler that does one thing: call the Scheduler's idempotent `ensureRunning()`, so the loop restarts within five minutes if it ever stops and no request comes in. It is a safety net, not the schedule: the Scheduler's alarm still runs every job, and nothing depends on the trigger firing. Whether it fires has not been verified; if it never does, nothing is lost.

## Duration

A Durable Object is billed for as long as it's active, waiting included, and a pending timer keeps an alarm's invocation open after its handler returns. Every Source call used `AbortSignal.timeout(8s)`, which can't be cancelled, so until 2026-12 a poll that took a fraction of a second held its object for 8 s, or for a live Game until its next poll 5 s later: LiveGame objects were active for the whole of a live Game. Calls now go through `withDeadline` (src/lib/sources/pool.ts), whose timer ends with the call, and ESLint rejects `AbortSignal.timeout`. Alarm wall time per class (`durableObjectsInvocationsAdaptiveGroups`) and active time (`durableObjectsPeriodicGroups`) in Cloudflare's analytics show whether it stays that way. Keep it in mind for anything else an object leaves pending: a `setTimeout`, or a fetch nobody waits for.
