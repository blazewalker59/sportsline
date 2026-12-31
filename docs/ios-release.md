# Releasing the iPhone app

How a build gets to TestFlight, and what has to exist first. Builds go from a Mac with `testflight.sh`;
the GitHub workflow has not sent one yet.

Send only what's on `main`: merge first, then build from a clean checkout of it, and tag the commit `testflight-<n>`
and push the tag.

## A build, once set up

```sh
native/ios/testflight.sh --check      # archives unsigned and checks it; no account needed, sends nothing
native/ios/testflight.sh --upload     # archives, signs, checks, uploads
native/ios/testflight.sh --package    # the same, stopping before the upload
native/ios/testflight.sh --send IPA   # uploads what --package made, as it is
```

Or on GitHub: Actions → "iPhone TestFlight" → Run workflow, with **upload** ticked. It only ever starts by hand.

- **Build number:** the UTC time (`202612241605`). It always grows, from CI or this Mac, with nothing to commit.
- **Version:** `MARKETING_VERSION` in `native/ios/App.xcconfig`, raised by hand. TestFlight doesn't need it to match the
  version being prepared in App Store Connect; submitting to the App Store does, so both are 1.0.
- **Refused before upload:** uncommitted changes, a key inside the repo, or anything `check-app.sh` finds.
- **Internal only:** builds are marked for TestFlight's internal testers (people on the App Store Connect team), which
  needs no review by Apple. For outside testers, see "Friends".
- A TestFlight build works for 90 days.

## Friends

People outside the App Store Connect team test through an **external** group, and Apple reviews the first build they're given.

```sh
EXTERNAL=1 native/ios/testflight.sh --package   # signed, not sent
```

- **It's the same app**, cash out and roster moves included. All `EXTERNAL=1` changes is that the build isn't marked for the
  team alone. That can't be changed later, so an internal build can never be given to them.
- **Selling is off for everyone until they turn it on.** The phone needs its Cash out switch, the person needs their own Kalshi
  key that can sell, and every sale is held to confirm (docs/design/iphone-cash-out.md). The server checks the first two
  for each price and each sale, whatever the app does.
- **Neither demo can sell.** "Try the demo" is all on the phone. The demo account's server refuses it.
- **Apple's notes have to match the build:** it can sell a position the person already holds, and can't open one.
- Sending it to App Store Connect, the group, the review and the invitations are each the owner's to start.

## What the owner creates once

In this order:

| # | What | Where | Goes to |
|---|---|---|---|
| 1 | Team ID | developer.apple.com → Membership details | Done: `SPORTSLINE_TEAM_ID` in `native/ios/App.xcconfig`, and `IOS_APP_IDS` in `wrangler.jsonc`. Not secret |
| 2 | App ID `dev.sportsline.phone`, explicit, with **Associated Domains** and **Push Notifications** | developer.apple.com → Identifiers | Nowhere |
| 3 | App record: iOS, any free name ("The name", below), that App ID, SKU `sportsline-ios` | App Store Connect → Apps → + | Nowhere |
| 4 | Export compliance answer | See below | Already in `Info.plist`; confirm it |
| 5 | API key, **team key**, role **Admin** | App Store Connect → Users and Access → Integrations | The three secrets below |
| 6 | Internal testing group with yourself in it, automatic distribution on | The app → TestFlight | Nowhere |

Admin is what lets Apple's cloud signing make the distribution certificate for the script, so there's no certificate or
profile to create, export or renew. The key can do a lot, so keep it only in the places below. If you'd rather use a
lesser role, a distribution certificate and profile would have to be made and stored instead.

### Secrets

| Secret | What | On GitHub (environment `testflight`) | On this Mac |
|---|---|---|---|
| `ASC_KEY_ID` | The key's id | Environment secret | Environment variable |
| `ASC_ISSUER_ID` | The team's issuer id | Environment secret | Environment variable |
| `ASC_KEY_P8` | The whole `AuthKey_….p8` file. Apple lets you download it once | Environment secret | The file itself, outside the repo (say `~/.appstoreconnect/`, mode 600), with its path in `ASC_KEY_PATH` |

Create the GitHub environment `testflight` with yourself as required reviewer and limit it to `main`, so no branch can
reach the key without your approval. The script refuses a key kept inside the repo.

### Export compliance

`Info.plist` says `ITSAppUsesNonExemptEncryption` = `false`, so builds don't wait on a question each time. **It's the
owner's declaration to make.** The app uses only standard encryption (TLS, for HTTPS and WSS), but from its own library
(rustls), not the iPhone's. Apple's table for that case
([Export compliance documentation for encryption](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption)):

> Your app uses an industry standard algorithm, not provided within the Apple operating system: Upload your French
> encryption declaration in App Store Connect. (Only required if you're distributing your app on the App Store in France.)

So `false` fits while the app isn't on the App Store in France. Before it is, file the French declaration or leave France
out. Apple leaves the US rules to the owner too, including whether a year-end self-classification report is due
([Complying with Encryption Export Regulations](https://developer.apple.com/documentation/security/complying-with-encryption-export-regulations)).

### The name

The App Store's name is typed in App Store Connect and is nowhere in the code. The name under the icon is
`CFBundleDisplayName` in `Info.plist`, "Sportsline". If the listing's name is taken, pick another there; nothing here changes.

### Sign-in's web address

`IOS_APP_IDS` in `wrangler.jsonc` (production) names the app to Apple, and is on `main`. **Deploy it before the first
install.** An iPhone asks Apple's servers, not ours, when the app is installed, and then only about once a week. Apple's
servers fetch our file within 24 hours ([Supporting associated domains](https://developer.apple.com/documentation/xcode/supporting-associated-domains)).
If the app is installed too early, sign-in still works by the `sportsline://` fallback; delete and reinstall to ask again.

## Rune's `scripts/ios-app` and App Store Connect

Its output (read at Rune `804d4a0`) is fine for the simulator, but would not pass. From reading the script:

| | What it does | What's needed |
|---|---|---|
| Icon | From a PNG: four small loose files. From an asset catalog: compiled, but Xcode's icon entries for `Info.plist` are thrown away | A 1024 px opaque icon in `Assets.car`, and its entries |
| Info.plist | No `DTPlatformName`, `DTSDKName`, `DTXcode` or `CFBundleSupportedPlatforms`; a custom file replaces everything, so the version, build number and icon options are ignored | Those keys, which show the SDK used |
| Export compliance | Not set | `ITSAppUsesNonExemptEncryption` |
| Privacy manifest | Says no restricted API is used | File times and system uptime are declared, as the binary calls them |
| Deployment target | 15.0 by default; `--deployment-target 17.4` works | 17.4 |
| Devices | iPhone and iPad, with landscape | iPhone, portrait |
| Signing | A certificate and profile already on the Mac; no archive, no symbols | A distribution signature, and symbols for crash reports |

So the app has a small Xcode project (`native/ios/Sportsline.xcodeproj`) instead: its one step of ours runs cargo, and
Xcode does the rest. It doesn't depend on Rune's script, so moving the pin doesn't affect it. `check-app.sh` tests each
row above on the built app, and compares the restricted APIs the binary really calls with the privacy manifest.

## On your own iPhone, without TestFlight

**From this Mac by cable.** A free Apple account is enough; the limits below are a free account's. You sign in to Xcode (Settings → Accounts), turn on
Developer Mode on the phone, and run `native/ios/device.sh` with your personal team's id and the phone's.

| Works | Doesn't |
|---|---|
| The app itself, on your own phone | Lasts **7 days**, then stops opening until it's installed again |
| Sign-in the Mac app's way (loopback) | **Associated Domains**, so not the universal link |
| Keychain, haptics | **Push** |
| | TestFlight, or anyone else's phone |

- It signs with `ios/Personal.entitlements`, which is empty. Leaving entitlements unset isn't enough: Xcode then still asks
  for the app's own, with Associated Domains, and a free team is refused.
- It uses its own id, `dev.sportsline.phone.personal`. **Never use `dev.sportsline.phone` with a free team**: an id it
  has used may not be available to the paid team.
- Loopback sign-in can fail if you leave the sheet for a passcode app, as iOS may suspend ours. Try again without leaving.
- **Beside the TestFlight app:** two apps, each with its own id, Keychain item and sign-in. Neither registers
  `sportsline://` with iOS, and this one signs in by loopback. Apple also gives a sign-in's answer only to the app that
  opened the sheet, whatever schemes others claim
  ([ASWebAuthenticationSession](https://developer.apple.com/documentation/authenticationservices/aswebauthenticationsession)).
- Apple also limits free accounts to 3 such apps on a phone.
- This registers your phone and a certificate with Apple under your account, so it's yours to run.
