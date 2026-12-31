# The reviewer's demo

Apple's reviewers need to see the whole app, and can't use a real Google, Kalshi or ESPN account. Lending them a real one would show someone's own money and leagues, and what they'd see would depend on the day's games.

## Decision

A demo sign-in with a user name and password: made-up teams, players, positions and leagues, in every tab, whatever's being played.

**Apart from everyone.** It has its own D1 database (`DEMO_DB`, the same migrations). A token that starts `sl_demo_` is taken aside in `src/server.ts` before anything else sees it, and served with an env that has that database, a LiveHub of its own, and none of the Worker's secrets (`src/lib/demo/env.ts`).

**The same code.** `/api/v1` itself answers, so the reviewer sees the real app's shapes. Only a list of routes that read and write the database alone is served; connecting accounts, selling, roster moves, phone alerts, and any route added later, are a 403 `demo`. A test runs all of it with the network cut off.

**Games worked out from the clock.** Two Games are always on. The same seed always plays the same Game, so nothing runs in the background: a request brings the database up to now, at most every half minute (`src/lib/demo/world.ts`). `/live` connects but sends nothing; the app sees new Plays when it next asks.

**Each sign-in is its own.** It starts fresh, and deleting the account or disconnecting something changes only that one. Twenty are kept, for thirty days after their last use, and their requests share one limit.

**One switch.** `DEMO_SIGN_IN` holds the user name and the password's SHA-256 (the password is long and random). `bunx wrangler secret delete DEMO_SIGN_IN --env production` turns the demo off and ends every sign-in to it, with no deploy.
