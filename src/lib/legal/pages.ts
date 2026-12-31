/**
 * The privacy, terms and support pages: plain HTML from the Worker, read by
 * anyone, signed in or not (docs/adr/0025). They say what the code does, so
 * a change to what's kept, for how long or who gets it changes them too.
 */

import { CONTACT_EMAIL } from './contact'
import { PRIVACY_PATH, SUPPORT_PATH, TERMS_PATH } from './paths'

/** When any of them last said something different. */
const CHANGED = 'December 30, 2026'

const mail = `<a href="mailto:${CONTACT_EMAIL}">${CONTACT_EMAIL}</a>`

interface Page {
  title: string
  body: string
}

const PRIVACY: Page = {
  title: 'Privacy',
  body: `
<p>Sportsline shows live games alongside your own Kalshi positions and fantasy teams. It’s a small personal project run by one person for friends. This page says what it keeps about you, who else gets any of it, and how to remove it.</p>
<p><strong>In short:</strong> no ads, no trackers, no analytics. Nothing is sold, and nothing is shared for anyone else’s own use. You can delete everything yourself at any time.</p>

<h2>What’s kept</h2>
<ul>
<li><strong>From signing in:</strong> your name, email address and picture, and the ID Google gives your account. With Sign in with Apple: the ID Apple gives you, and the name and email you choose to share.</li>
<li><strong>Your sign-ins:</strong> when each was made and last used, its device name, and for browsers the IP address and browser type.</li>
<li><strong>If you connect Kalshi:</strong> the key or sign-in that reads your account, and your positions, trades and results. A key that can sell is kept only if you add one yourself.</li>
<li><strong>If you connect ESPN:</strong> the session your ESPN sign-in gives (not your password), and your leagues, including the other teams in them.</li>
<li><strong>If you connect Sleeper:</strong> your user name and your leagues.</li>
<li><strong>What you do here:</strong> teams and players you follow, reactions, settings, how far you’ve read, and any trade or lineup change you make through Sportsline.</li>
<li><strong>If you turn on alerts:</strong> the address Apple or your browser gives for reaching your device, and its time zone.</li>
</ul>
<p>Your Kalshi and ESPN access is encrypted with keys that aren’t in the database. The iPhone and Mac apps keep their sign-in in the device’s Keychain.</p>

<h2>Who else gets something</h2>
<ul>
<li><strong>Cloudflare</strong> runs the site, the database and the logs, so everything above is on its servers.</li>
<li><strong>Google</strong> or <strong>Apple</strong> knows that you signed in here.</li>
<li><strong>Kalshi, ESPN and Sleeper</strong> get requests made with your access, only if you connect them. That’s how your positions and teams are read, and how a trade or lineup change you ask for is made.</li>
<li><strong>Apple, and your browser’s maker,</strong> deliver alerts. An alert’s words can name your position or player. Apple can read alerts to an iPhone; alerts to a browser are encrypted on the way.</li>
<li><strong>Picture hosts</strong> (ESPN, MLB, the NHL, Sleeper, Google) see your IP address when a logo or photo loads.</li>
<li><strong>An AI app you connect yourself</strong> on the Agents page can read your positions and fantasy leagues. What it does with them is up to that app. Sportsline sends nothing to any AI company by itself.</li>
</ul>
<p>Other people here see how many reactions a play got, never whose. The person who runs Sportsline sees your name, email, roughly when you last used it, and which services you’ve connected. As on any site, they could also read the database itself; your Kalshi and ESPN access is encrypted there.</p>

<h2>How long</h2>
<ul>
<li>Your information stays until you remove it. Disconnecting Kalshi, ESPN or Sleeper deletes your access and what was read with it.</li>
<li>An app you haven’t opened for 180 days is signed out.</li>
<li>Logs of errors are kept up to 7 days. They’re written without your positions, teams or access.</li>
<li>The database can be put back to how it was up to 30 days ago, in case something breaks. After you delete your account, that’s the last place it exists, and it’s gone within 30 days.</li>
</ul>

<h2>Deleting it all</h2>
<p>In the iPhone app: Settings, then <strong>Delete my account</strong>. On the web: your picture, <strong>Your account</strong>, then <strong>Delete my account</strong>. It happens at once and can’t be undone. Nothing changes at Kalshi, ESPN or Sleeper. If you made a key on Kalshi for this, you can also remove it there.</p>

<h2>Cookies</h2>
<p>One keeps you signed in, one remembers your time zone, and a short-lived one is used while you sign in. Your browser also remembers a few display choices, like light or dark. That’s all.</p>

<h2>Questions</h2>
<p>To ask anything, get a copy of what’s kept about you, or have something corrected, write to ${mail}. That address forwards to a Gmail inbox. Sportsline isn’t for anyone under 18. If this page changes, so does the date at the top.</p>`,
}

const TERMS: Page = {
  title: 'Terms',
  body: `
<p>Sportsline is a personal project shared with friends, free of charge. By using it you agree to this.</p>
<ul>
<li><strong>It’s for adults.</strong> You must be 18 or over, and allowed to use Kalshi where you live if you connect it.</li>
<li><strong>It isn’t Kalshi, ESPN or Sleeper.</strong> Sportsline isn’t made, approved or sponsored by them, by any league or by any team. Their names belong to them, and their own terms still apply to your accounts there.</li>
<li><strong>It can be late or wrong.</strong> Scores, prices, positions and points come from elsewhere. Check with Kalshi or your league before you act on anything that matters.</li>
<li><strong>It isn’t advice.</strong> Nothing here tells you to buy, sell or bet on anything. Sportsline takes no bets and holds no money. Your positions are between you and Kalshi, and you can lose what you put in.</li>
<li><strong>Your account is yours to look after.</strong> Connect only accounts that belong to you, and don’t share your sign-in.</li>
<li><strong>Don’t misuse it.</strong> No breaking in, overloading it or using it to get at anyone else’s information.</li>
<li><strong>It may change or stop.</strong> It comes as it is, with no promise that it will keep working. As far as the law allows, the person who runs it isn’t responsible for losses from using it.</li>
</ul>
<p>You can stop at any time by <a href="${SUPPORT_PATH}#delete">deleting your account</a>. What’s kept about you is on the <a href="${PRIVACY_PATH}">privacy page</a>. Questions: ${mail}.</p>`,
}

const SUPPORT: Page = {
  title: 'Support',
  body: `
<p>Write to ${mail} and say what happened and on which device. Please don’t send passwords or keys.</p>

<h2>It says I’m not on the list</h2>
<p>Sportsline is just for friends right now. Ask whoever invited you to add the email you signed in with. If you hid your email with Apple, send them the address the app shows.</p>

<h2>Kalshi, ESPN or Sleeper stopped updating</h2>
<p>Their sign-in may have run out. Disconnect it and connect it again: in the app’s Settings, or under Predictions and Fantasy on the web.</p>

<h2>I’m not getting alerts</h2>
<p>Turn them on in Sportsline’s settings, and allow notifications for Sportsline in your device’s own settings. On an iPhone’s browser, add Sportsline to the Home Screen first.</p>

<h2>I lost my phone or Mac</h2>
<p>On the web, open <strong>Agents</strong> and revoke that device. It’s signed out at once.</p>

<h2 id="delete">I want to delete my account</h2>
<p>In the iPhone app: Settings, then <strong>Delete my account</strong>. On the web: your picture, <strong>Your account</strong>, then <strong>Delete my account</strong>. Nothing changes at Kalshi, ESPN or Sleeper. If you can’t sign in, write to us from the email on the account.</p>`,
}

const PAGES: Record<string, Page> = {
  [PRIVACY_PATH]: PRIVACY,
  [TERMS_PATH]: TERMS,
  [SUPPORT_PATH]: SUPPORT,
}

export const isLegalPath = (path: string): boolean => path in PAGES

/** Where the pages are, for the apps to link to; null until published. */
export function legalUrls(origin: string, contact: string = CONTACT_EMAIL) {
  const at = (path: string) => (contact ? `${origin}${path}` : null)
  return {
    privacyUrl: at(PRIVACY_PATH),
    termsUrl: at(TERMS_PATH),
    supportUrl: at(SUPPORT_PATH),
  }
}

export function serveLegal(
  request: Request,
  url: URL,
  contact: string = CONTACT_EMAIL,
): Response {
  if (request.method !== 'GET' && request.method !== 'HEAD')
    return new Response('Method not allowed', {
      status: 405,
      headers: { allow: 'GET, HEAD' },
    })
  // Nobody to write to: not ready to be read.
  if (!contact) return new Response('Not found', { status: 404 })
  const { title, body } = PAGES[url.pathname]
  return new Response(request.method === 'HEAD' ? null : html(title, body), {
    headers: {
      'content-type': 'text/html; charset=utf-8',
      'cache-control': 'public, max-age=300',
    },
  })
}

/** Signal's colors (src/styles.css), with nothing to load. */
const html = (title: string, body: string) => `<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<title>${title} · Sportsline</title>
<style>
:root{--bg:#e9e8e3;--surface:#f5f4ef;--fg:#121212;--muted:#64635d;--line:#d6d5ce;--signal:#ff4f00}
@media (prefers-color-scheme:dark){:root{--bg:#111;--surface:#1a1a1a;--fg:#ecebe6;--muted:#8f8e88;--line:#262626}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.6 Inter,system-ui,-apple-system,sans-serif;-webkit-text-size-adjust:100%}
.page{max-width:40rem;margin:0 auto;padding:max(env(safe-area-inset-top),1.25rem) 1.25rem 4rem}
header{display:flex;flex-wrap:wrap;align-items:center;gap:.5rem 1.25rem;margin-bottom:1.5rem}
header a{color:var(--muted);font-size:.875rem;padding:.5rem 0}
header a.home{color:var(--fg);font-weight:800;font-size:1.125rem;text-decoration:none;margin-right:auto}
.home i{display:inline-block;width:.5rem;height:.5rem;border-radius:50%;background:var(--signal);margin-left:.15rem}
main{background:var(--surface);border-radius:18px;padding:1.5rem 1.25rem}
@media (min-width:40rem){main{padding:2rem}}
h1{font-size:1.75rem;line-height:1.2;margin:0 0 .25rem;letter-spacing:-.02em}
h2{font-size:1.125rem;margin:2rem 0 .5rem}
p,ul{margin:0 0 1rem}ul{padding-left:1.25rem}li{margin-bottom:.5rem}
a{color:inherit}.when{color:var(--muted);font-size:.875rem;margin-bottom:1.25rem}
main> :last-child{margin-bottom:0}
</style></head>
<body><div class="page"><header><a class="home" href="/">Sportsline<i></i></a>
<a href="${PRIVACY_PATH}">Privacy</a><a href="${TERMS_PATH}">Terms</a><a href="${SUPPORT_PATH}">Support</a></header>
<main><h1>${title}</h1><p class="when">Last changed ${CHANGED}</p>${body}
</main></div></body></html>`
