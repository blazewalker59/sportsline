# Sign in with Apple, in the iPhone app

Guideline 4.8: an app that signs people in with Google must also offer a sign-in that lets them keep their email private. Sign in with Apple is that.

## Decision

**Native, one request.** iOS gives the app an identity token; the app sends it to `POST /native/connect/apple` and gets a device token, as Google's sign-in ends with (0013). No web page, no redirect.

**Better Auth still decides who someone is.** It checks Apple's signature, issuer and audience (our bundle id or its development build's) and the nonce, then finds or makes the account through the same code as Google, so the sign-up list (0023) holds here too. We add what it doesn't: a token over ten minutes old, or used before, is refused. `/api/auth` itself takes no Apple token.

**One person, two buttons.** An Apple sign-in joins an account that exists only when Apple says the address is verified and it's the same one. A hidden address never matches, so it's a second account, which the app warns of under the buttons.

**Hidden addresses go on the list as they are.** Apple gives a person one address per developer team and keeps it, so a refusal tells the app the address, the friend sends it to the owner, and it's added like any other.

**Deleting an account tells Apple,** as Apple asks. That takes a Sign in with Apple key, which only the owner can make (`APPLE_SIGN_IN_KEY_ID`, `APPLE_SIGN_IN_PRIVATE_KEY`). With one, the app's one-use code is traded for a refresh token, kept sealed for the revocation and nothing else. Without one, everything else works and Apple isn't told. A sign-in from before the key has nothing to revoke with until it's used again.

`APPLE_SIGN_IN` in wrangler.jsonc switches it off.
