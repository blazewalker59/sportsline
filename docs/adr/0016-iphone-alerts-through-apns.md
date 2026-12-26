# iPhone Alerts through APNs, sent from the Worker

The iPhone app needs Alerts with the app closed. iOS delivers those only through Apple's push service (APNs). Web Push already does this for browsers, with its own rules, levels and dedupe.

## Decision

**A phone is another device in `push_subscriptions`.** Its endpoint is `apns:<environment>:<device token>`, and the new nullable `token_id` names the API token it signed in with. Every query that finds whom to Alert already reads that table, so phones follow the same rules and levels with no more queries. `sendAlert` (src/lib/push/send.ts) picks Web Push or APNs from the endpoint. Admins' error pushes go only to browsers.

**A phone's token lives as long as its sign-in.** Signing out, revoking on the Agents page and retiring the oldest device delete it in the same batch, and registering inserts from the API token's own unrevoked row, so a late registration can't bring one back. A device token another sign-in held moves to the new one. APNs answering 410, `BadDeviceToken` or `DeviceTokenNotForTopic` deletes it, whichever Alert was being sent; the app registers again at each launch.

**The Worker talks to APNs itself.** APNs accepts only HTTP/2. A Worker's `fetch` gets there from Cloudflare's network (checked 2026-12-25: APNs' own answers from both hosts, 6 of 6), though Cloudflare documents no promise, and local `workerd` can't. Tests use a stand-in.

**One signer.** APNs takes an ES256 JWT, refusing one over an hour old and new ones more than every 20 minutes. Many Durable Objects send Alerts, so the Scheduler, of which there is one, signs it, at most every 45 minutes and only when an Alert needs it. Each isolate keeps a copy for up to 50. Nothing polls.

**Off until there's a key.** `APNS_KEY_ID` and `APNS_PRIVATE_KEY` are Worker secrets (`APNS_SANDBOX_…` for builds run from Xcode). The team and topic come from `IOS_APP_IDS`. Without a key for an environment, `/api/v1/alerts/phone` says so and keeps nothing, and phones already kept are skipped, not deleted.

**LiveGame doesn't wait on Apple.** Its poll hands the iPhones' sends to `waitUntil`; each gives up after 5 seconds.

**The cap on Alerts a Game counts Alerts, not devices.** It was asked once a device, so a second device halved what its Viewer heard. It's now asked once an item a Viewer.

## Consequences

- Rolling back the Worker is safe with the column in place. The older code treats an `apns:` endpoint as a dead subscription: it deletes the row without sending, and the app registers again at its next launch.
- Someone with Alerts on in both a browser and the iPhone app gets each one on both, including on one iPhone that also has the web app on its Home Screen.
