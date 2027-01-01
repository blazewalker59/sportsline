# Connecting Kalshi, ESPN and Sleeper from the phone

Connecting an account meant the web app on a computer: a private key pasted for Kalshi (0003), a bookmarklet for ESPN (0004). Someone with only the iPhone app couldn't do either. Now the app does all three over `/api/v1/connections`, through the same functions the web's server functions call (`src/lib/kalshi/connect.ts`, `src/lib/fantasy/connect.ts`).

## Kalshi: its own sign-in first, a key of ours second

ADR 0003 found no delegated read access. There is some now: Kalshi's hosted MCP connector takes OAuth 2.1 with PKCE from any app that publishes a [Client ID Metadata Document](https://docs.kalshi.com/getting_started/mcp.md), and its portfolio scope only reads. The Viewer signs in on Kalshi's page and taps Authorize. We ask for `read::mcp_portfolio` alone and refuse an answer that carries anything that isn't `read::`.

- **Who finishes it.** Kalshi returns to `/native/kalshi/done`, which only hands the answer on to the app; the app finishes with its own token. What was begun is stored under, and sealed to, the Viewer who began it, so a page someone else began can't put this Viewer's Kalshi on their account.
- **Tokens.** One sealed value in the `kalshi_accounts` row a key would use (`key_type = 'sign-in'`), bound to the Viewer and its own purpose. No migration. A refresh token may work once, so one request at a time replaces it, by writing over the exact value it read.
- **Two readers.** Portfolio reads use the Viewer's token. Market data must be signed on Cloudflare, so for these Viewers it's read with the service account's key (0006). `src/lib/kalshi/portfolio.ts` keeps the two apart, and `loadAccount` answers null for a sign-in, so nothing can read the service account's holdings as if they were the Viewer's.
- **No guessing.** The connector's answers aren't documented field by field. One we don't recognise is an error, never an empty portfolio; it's read once before the sign-in counts as connected; and part of a list closes nothing.
- **Limits.** It stops at three pages, so old fills are read a market at a time, twenty a sync, and very old history may stay undated.
- **Off quickly.** `KALSHI_SIGN_IN` in wrangler.jsonc. Off, the app connects with a key.

It's documented for assistants, so it may close to apps like this one. The second way doesn't depend on it: we make an Ed25519 key pair, the Viewer pastes its **public** half into Kalshi's "Create key" with only Read ticked, and brings back the key's ID. We check with Kalshi that the key only reads, as before. The private half is never shown, downloaded or copied. The web still takes a pasted key.

## ESPN: its own sign-in page, inside the app

ESPN has no sign-in for other apps (0004), so the app shows ESPN's page in a web view of its own, with nothing kept on the phone afterwards, and sends the two session cookies ESPN sets, once. The Viewer types their password to ESPN, not to us. They're a full ESPN session: the app says so, and roster moves stay off until switched on (0010). Leagues, public or private, come from their ESPN profile.

Three things about that sign-in aren't obvious (found January 2027, when someone with leagues was told they had none):

- **ESPN sets `espn_s2` before the `SWID` it goes with.** Opening its page gives anyone a visitor's `SWID`, without braces; signing in writes `espn_s2` first and `{SWID}` a moment later. The app waits for the braces, and `/connections/espn` refuses a `SWID` without them.
- **The profile isn't behind the sign-in.** It answers anyone who has the `SWID`, so it proves nothing. A private league does: connecting reads one, and ESPN refusing it means the sign-in is no good. With no leagues listed there's nothing to ask for, so nobody is told they're signed in.
- **No profile isn't no leagues.** A 404 for the profile is kept as its own answer (`found` on `espn_accounts`, counts only) and said as such.

A league discovery misses can be added by its link. It's read before it's kept, so one that can't be read leaves nothing behind.

## Consequences

- `account` on a device token can now connect and disconnect accounts. It can't read what was connected, or add anything that sells or changes a roster.
- Disconnecting Kalshi also forgets the key that can sell, and rejects proposals waiting on it. Connecting another ESPN or Sleeper account starts afresh, with roster moves off.
- The web is unchanged: same screens, same calls.
