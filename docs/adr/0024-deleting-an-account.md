# Deleting an account removes everything, at once

A person can delete their account themselves, in the app (Apple's guideline 5.1.1(v)) and on the web's Your account screen, through the same function (`src/lib/viewer/deleteAccount.ts`).

## Decision

**One batch, no grace period.** Every table that belongs to a Viewer has a foreign key to `user` that cascades, so deleting that row takes connections and their sealed credentials, Predictions, Fantasy, Follows, Reactions, devices, sessions and tokens with it. Seven tables name a Viewer without one (the sign-up list, begun connections, two switches, alert marks, job heartbeats, an error's context); the same batch clears those. It either all happens or none does. From then on every sign-in of theirs is refused.

**Then what runs for them.** Their ViewerSync stops and empties itself, their LiveCard takes the card off their phones and empties itself, their `/live` sockets close (4401), and Kalshi is told to end a sign-in we hold. The account is already gone, so none of these can fail the request; each also stops by itself on finding nobody there.

**Nothing changes elsewhere.** No position is sold and no roster touched. An API key made by hand on Kalshi stays on Kalshi until its owner removes it there.

**They leave the sign-up list too,** since that's their email. Coming back takes being added again.

**A test keeps it true.** `deleteAccount.test.ts` puts two people in every table there is, deletes one, and looks for their id and email in the whole database. A new table is covered the day it's added.

## What's left, and for how long

- D1's Time Travel can bring the whole database back to an earlier minute, for up to 30 days. There are no other backups of it.
- Cloudflare’s logs of the Worker, up to 7 days, and its restore points for the objects above, up to 30.
- A Game's object remembers when it last sent each Viewer id an Alert, until that Game is final.
- A signed-in browser's cookie holds the name and email for a few minutes after; nothing accepts it for longer.
