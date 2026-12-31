# Privacy, terms and support, served by the Worker

Friends need to know what's kept about them, Apple's review asks for a privacy policy and a support address, and Google's sign-in screen links to one.

## Decision

`/privacy`, `/terms` and `/support` are plain HTML from the Worker (`src/lib/legal/pages.ts`), ahead of the app's sign-in gate: read by anyone, with nothing to load and no script. They describe what the code does, so a change to what's kept, for how long, or who gets it, changes the page in the same pull request.

The contact address is one setting (`src/lib/legal/contact.ts`). Without it the pages are 404s and `/native/connect/options` gives the apps no links, so they can't be published with nobody to write to. It's an address of the site's own that forwards to the owner, whose own address appears nowhere here.

Google's access and ID tokens are no longer stored at sign-in: nothing used them.
