# New accounts only for emails on the owner's list

Any Google account could make a Sportsline account. It's for the owner and a few friends, so now a new account needs the owner's say-so first.

## Decision

**A list in D1, edited on the admin screen.** `sign_up_list` holds the emails that may join. The owner adds or removes one under "Sign-up list" on `/admin`, and it counts from the next sign-in: no deploy, and nobody's address in this public repo. It's the only thing that screen changes (docs/adr/0018), behind the same `ownerMiddleware`.

**Checked where an account is made.** Better Auth's `user.create.before` hook (`src/lib/auth/server.ts`) refuses anyone who isn't listed, before a row is written. The web, the iPhone, the Mac and anything added later all make accounts there, so none can skip it. An account that exists is never checked, so taking someone off the list doesn't sign them out or lock them out. `ADMIN_EMAILS` may always join.

**Only a verified address.** Someone else's address typed into a new account proves nothing.

**What counts as the same address.** Case and spaces are ignored. For Gmail, so are dots and anything after a `+`: Google delivers them all to one person, who may not know which way Google spells theirs. Elsewhere those can be different people. An address Apple made up to hide someone's own (`@privaterelay.appleid.com`) is matched as it is: it stays the same for one person in this app, so it can be listed like any other.

**Being turned away.** The browser returns to the front door as `/?error=not_invited`, which says they aren't on the list and who to ask. An app's sign-in gets the same word in its redirect. Nothing about them is stored.

## Considered Options

- **A secret or a variable.** Private, but an edit means the command line, and a mistake can lose the whole list.
- **Invite codes.** They work whatever address someone uses, but a code can be passed on, and the owner would have to make, send and track them.
- **Google's own test-user list.** It only holds Google sign-ins, and refuses people with Google's error page.
