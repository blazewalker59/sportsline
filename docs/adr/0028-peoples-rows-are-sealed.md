# People's rows are sealed

Sportsline's owner looks after the database, and their friends' positions, trades and fantasy teams are in it. Opening a table to fix something shouldn't show them by accident.

Status: proposed. Nothing is sealed until `SEAL_ROWS` is set.

## What this does, and what it doesn't

What somebody has is encrypted before it's written to D1 and opened when the app reads it. Somebody browsing D1, a copy of it that leaks, or an agent running a query sees ciphertext.

**It isn't end to end.** The server opens rows to sync, send Alerts and answer the apps, so whoever can deploy code or take the secret can open them too. The owner can do both. This stops browsing, accidents and a leaked database; it doesn't stop the owner acting on purpose, and nothing here may say that it does.

We considered keeping rows only on each person's phone. Alerts, Live Activities, the website, Agents and syncs while the app is closed all need them on the server.

## How

- **A data key per person**, random, in `data_keys`, wrapped with `ROW_ENCRYPTION_KEY`: a Worker secret of its own, not one of those that seal Kalshi and ESPN access. The markets everyone shares have a key of their own (`*`).
- **Values** are AES-256-GCM with a random IV, tied to the person, table, column and row, so one moved elsewhere doesn't open. Short ones are padded, so their length says little.
- **Ids that are looked up** (a market, a Game, a Player, a league) are encrypted so that the same id gives the same text under one person's key. Queries and indexes still work. Two people holding the same market have different text.
- **One list** (`src/lib/sealed/tables.ts`) says what's sealed. A test fails when a new column or table isn't on it or on the list of readable ones.
- **The API doesn't change.** Ids are plain in memory, in answers and in addresses.

## Where it all is

| Where | What's there | Now |
| --- | --- | --- |
| `predictions`, `prediction_legs` | market, side, title, contracts, cost, profit, result, Game, Team, Player | Sealed. Readable: how many, open or settled, when |
| `record_parts`, `record_entries` | the Record's copy of settled ones ([0029](./0029-the-record-is-kept-in-parts.md)) | Sealed. Readable: how many, and which part |
| `cash_outs`, `cash_out_quotes`, `trade_proposals`, `bet_requests`, `trend_picks` | what was sold, asked for or suggested, and for how much | Sealed. Readable: status, method, times, which Agent or device |
| `fantasy_leagues` and the tables under it, `who_has`, `fantasy_moves`, `lineup_changes`, `fantasy_big_nights` | leagues, team names, rosters, Matchups, scores, moves | Sealed. Readable: sport, season, week, on or off, whether a row is a starter, times |
| `sleeper_accounts` | user name and id | Sealed |
| `api_idempotency` | kept answers to writes | Sealed. Readable: response status |
| `alert_marks` | which Prediction was Alerted | Market sealed; whose it is stays readable |
| `kalshi_markets`, `kalshi_prices`, `kalshi_events`, `kalshi_targets` | nobody's rows, but each is there because somebody held it | Names and ids sealed under the shared key. Readable: prices, status, result, times |
| `kalshi_accounts`, `kalshi_trade_keys`, `espn_accounts` | access | Already sealed ([0003](./0003-viewer-kalshi-keys-encrypted-read-only.md), [0004](./0004-espn-fantasy-session-cookies-encrypted.md)). Readable: who's connected, since when |
| `user`, `session`, `account`, `api_tokens`, devices | name, email, sign-ins, push addresses | Readable: signing in and sending look these up |
| `follows`, `reactions`, settings | teams and players followed, reactions, choices | Readable. They're matched to every Play in SQL |
| `job_runs`, `error_events` | `espn:<person>`, and whose request failed | Readable: that a sync ran. Messages already have ids and tickers taken out |
| LiveCard storage | what a Live Activity shows | Sealed |
| LiveGame storage | whose cards are on a Game, and why | Sealed. Readable until the Final: who was Alerted about it, and when |
| ViewerSync, LiveHub, Scheduler storage | due times, refresh counts, a cash out's id, open sockets' filters | Readable; names no position |
| Alerts on their way out | the Alert's words | As before: Apple can read an iPhone's; a browser's are encrypted |
| Logs | counts and redacted errors ([redact.ts](../../src/lib/ops/redact.ts)) | No change |
| KV, R2, queues, the Cache API | not used | |
| Time Travel | every version of D1 for up to 30 days | Rows from before they were sealed stay plain there until it runs out |

**What can still be worked out.** How many Predictions somebody has, when they made them and when they settled. With effort, a market's row could be matched to Kalshi's public prices, and a market first seen the minute a Prediction was made suggests that it's theirs.

## The secret

- **Losing it loses every sealed row**, for good. Positions and leagues can be read again from Kalshi, ESPN and Sleeper; the history Sportsline alone keeps (Who Has?, trends, moves, price history) can't. Keep a copy in a password manager before turning this on.
- **Missing while rows are sealed**, what reads them fails rather than showing nothing or writing plain ones. Putting the secret back mends it.
- **Changing it:** set the old one as `ROW_ENCRYPTION_KEY_OLD` and the new one as `ROW_ENCRYPTION_KEY`. The next sweep wraps each data key again and touches no row. Then delete the old one.
- **Deleting an account** deletes its data key last. Time Travel still has key and rows for up to 30 days, so until then a restored copy and the secret together would open them.

## Turning it on

Each step is a secret set with `bunx wrangler secret put <NAME> --env production`, with no deploy, and waits for the owner.

1. Deploy. The migration only adds `data_keys` and `plain_rows`. Nothing else changes.
2. Save a new `ROW_ENCRYPTION_KEY` somewhere safe, then set it.
3. `SEAL_ROWS=owner`: the owner's own rows, for a few days.
4. `SEAL_ROWS=everyone`: everybody's, and the shared markets. People who join later are sealed in their first minutes.
5. Later, by itself: `CLEAR_PLAIN_ROWS=yes` clears the plain copies. Until then `plain_rows` is as readable as the tables were.
6. Time Travel's plain versions are gone 30 days after that.

The Scheduler looks every ten minutes, and a person's ViewerSync each time it runs. For each person one of them makes a key, waits until every running request can use it, moves their rows from their own ViewerSync (so no sync of theirs runs beside it), and passes again for any written plain meanwhile. Each batch leaves every row in one form or the other, and both are read, so it can stop anywhere and carry on. A row is opened again and compared before it replaces the plain one. Nobody's rows move while a lineup change or roster move of theirs is on its way to ESPN.

**Going back.** Never deploy, revert to or roll back to a version from before this while any row is sealed: it would show ciphertext and write plain rows beside it. `SEAL_ROWS=undo` first takes every row back out, including what was written since. It's finished when this is 0: `select count(*) from data_keys where state <> 'plain'`. The plain copies aren't used for this; they're there in case opening ever fails.

## What it costs

Cloudflare's local runtime, made-up people: 800 Predictions, 4,100 Legs, 126,000 prices, the first person with 600 of the Predictions. Median of 25, in milliseconds.

| Read | Plain | Sealed | Trips to D1 |
| --- | --- | --- | --- |
| Predictions | 17 | 46 | 25, as before |
| The whole Record | 15 | 70 | 3, as before |
| One Prediction | 1.6 | 1.6 | 4, as before |
| Fantasy leagues | 1.0 | 1.3 | 1, as before |
| Timeline | 6 | 11 | 17, as before |
| Need | 8 | 12 | 20, as before |
| A Live Activity's stakes | 2.3 | 4.5 | 6, as before |
| Which Games to follow | 2.4 | 5.6 | 2, now 3 |

"Trips" compares this code with and without a key. Some reads gained one in the change itself, as SQL can't join a sealed column to a public table: the Record went from one to two in its summary. Whose key is whose is looked up once a minute, and at each read while somebody's rows are being moved.

Sealing everybody took 4 seconds and 1,226 trips, and undoing it 2 seconds and 826. In production each trip crosses a network, so expect a minute or so of work. The largest single run was 401 trips, under the free plan's 1,000 an invocation. It writes over 250,000 rows once, mostly price history, which is more than the free plan's 100,000 a day. The database grew from 15 to 62 MB with the plain copies.

Alerts about Predictions, with nothing new: 6 to 12 ms. With twelve to send: 11 to 29. No more trips.

Not measured here: anything against production.

## Worth adding

- **Nothing that opens rows outside the app.** No script, route or admin screen; the README says so. In place.
- **A record when something unusual reads somebody's rows.** Each key opened outside that person's own request or sync could leave a line they can see in Settings. It would catch accidents, not somebody able to change the code. Not built.
- **Fewer ways in:** a D1 token that can't read, for agents. Not built.

## The privacy page, when it's on

Goes live with step 4, and not before. Under "What's kept", in place of "Your Kalshi and ESPN access is encrypted with keys that aren't in the database":

> Your positions, trades, results and fantasy leagues are encrypted in the database, each person's with their own key. So is your Kalshi and ESPN access. The teams and players you follow, your reactions and your settings aren't.

Under "Who else gets something", in place of "As on any site, they could also read the database itself; your Kalshi and ESPN access is encrypted there":

> Looking in the database, they'd see how many positions you have and when you made them, but not what they are. Sportsline itself has to open them to show them to you and send alerts, so the person who runs it could still get to them by changing how it works. Encryption stops them being seen by accident, or by someone who gets a copy of the database.

Under "How long", until 30 days after step 5:

> Copies from before your information was encrypted are kept for a short while in case something breaks, then deleted.
