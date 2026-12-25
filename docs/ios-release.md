# Releasing the iPhone app

How a build gets to TestFlight, and what has to exist first. **Nothing here has been run against Apple yet**: there's
no Team ID, and signing, uploading and cloud certificates are unproven until enrollment clears.

## A build, once set up

```sh
native/ios/testflight.sh --check      # archives unsigned and checks it; no account needed, sends nothing
native/ios/testflight.sh --upload     # archives, signs, checks, uploads
```

Or on GitHub: Actions → "iPhone TestFlight" → Run workflow, with **upload** ticked. It only ever starts by hand.

- **Build number:** the UTC time (`202612241605`). It always grows, from CI or this Mac, with nothing to commit.
- **Version:** `MARKETING_VERSION` in `native/ios/App.xcconfig`, raised by hand.
- **Refused before upload:** uncommitted changes, a key inside the repo, or anything `check-app.sh` finds.
- **Internal only:** builds are marked for TestFlight's internal testers (people on the App Store Connect team), which
  needs no review by Apple. For outside testers, set `INTERNAL_ONLY=false`; the first such build is reviewed.
- A TestFlight build works for 90 days.

## What the owner creates once

After enrollment clears, in this order:

| # | What | Where | Goes to |
|---|---|---|---|
| 1 | Team ID | developer.apple.com → Membership details | `SPORTSLINE_TEAM_ID` in `native/ios/App.xcconfig`, and `public/.well-known/apple-app-site-association` in the API. Not secret |
| 2 | App ID `dev.sportsline.phone`, explicit, with **Associated Domains** and **Push Notifications** | developer.apple.com → Identifiers | Nowhere |
| 3 | App record: iOS, "Sportsline" (or another name if it's taken), that App ID, SKU `sportsline-ios` | App Store Connect → Apps → + | Nowhere |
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

`Info.plist` says `ITSAppUsesNonExemptEncryption` = `false`, so builds don't wait on a question each time. The app uses
only standard encryption, for HTTPS and WSS. But that code is its own (rustls), not the iPhone's, and Apple asks about
that case separately, with extra paperwork for France. **It's the owner's declaration to make**: go through App Store
Connect's questions once, and if they ask for documents, change the key before the first upload.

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

## On your own iPhone before enrollment clears

**A free Apple account can do it**, from this Mac by cable. You sign in to Xcode (Settings → Accounts), turn on
Developer Mode on the phone, and run `native/ios/device.sh` with your personal team's id and the phone's.

| Works | Doesn't |
|---|---|
| The app itself, on your own phone | Lasts **7 days**, then stops opening until it's installed again |
| Sign-in the Mac app's way (loopback) | **Associated Domains**, so not the universal link |
| Keychain, haptics, local notifications | **Push** |
| | TestFlight, or anyone else's phone |

- It signs with `ios/Personal.entitlements`, which is empty. Leaving entitlements unset isn't enough: Xcode then still asks
  for the app's own, with Associated Domains, and a free team is refused.
- It uses its own id, `dev.sportsline.phone.personal`. **Never use `dev.sportsline.phone` with a free team**: an id it
  has used may not be available to the paid team.
- Loopback sign-in can fail if you leave the sheet for a passcode app, as iOS may suspend ours. Try again without leaving.
- Apple also limits free accounts to 3 such apps on a phone.
- This registers your phone and a certificate with Apple under your account, so it's yours to run.
