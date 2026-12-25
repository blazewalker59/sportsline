#!/bin/sh
# Builds the iPhone app for TestFlight and uploads it (docs/ios-release.md).
#   ios/testflight.sh --check     archive unsigned and check it; needs no account, sends nothing
#   ios/testflight.sh --package   and sign it for distribution, stopping before the upload
#   ios/testflight.sh --upload    and upload it
#   ios/testflight.sh --send IPA  upload one --package made, as it is: nothing is built again
# All but --check need SPORTSLINE_TEAM_ID in App.xcconfig, and in the environment:
#   ASC_KEY_ID, ASC_ISSUER_ID    the App Store Connect API key's ids
#   ASC_KEY_PATH                 the key's .p8 file, outside the repo
# Apple makes and keeps the distribution certificate (cloud signing); none is stored here.
set -eu
cd "$(dirname "$0")/.."
mode="${1:-}"
sent="${2:-}"
case "$sent" in ""|/*) ;; *) sent="$OLDPWD/$sent" ;; esac
case "$mode" in --check|--package|--upload) ;; --send) [ -f "$sent" ] || { echo "no such ipa: $sent" >&2; exit 2; } ;; *) sed -n '2,12p' "$0"; exit 2 ;; esac
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
# Setting a Lineup isn't approved for a phone (docs/design/iphone.md, "ROSTER").
case ",${SPORTSLINE_FEATURES:-},${FEATURES:-}," in *lineup*) echo "testflight.sh: not with lineup" >&2; exit 2 ;; esac
if grep -Eq '^default *=.*lineup' Cargo.toml || grep -q 'lineup' ios/App.xcconfig ios/Sportsline.xcodeproj/project.pbxproj; then echo "testflight.sh: lineup is switched on in the project" >&2; exit 2; fi
fail() { echo "testflight.sh: $*" >&2; exit 1; }
# Cash out isn't approved for a phone (docs/design/iphone-cash-out.md).
case ",${SPORTSLINE_FEATURES:-},${FEATURES:-}," in *cash-out*) echo "testflight.sh: not with cash-out" >&2; exit 2 ;; esac
if grep -Eq '^default *=.*(cash-out)' Cargo.toml || grep -q 'cash-out' ios/App.xcconfig ios/Sportsline.xcodeproj/project.pbxproj; then echo "testflight.sh: cash-out is switched on in the project" >&2; exit 2; fi
team="$(sed -n 's/^SPORTSLINE_TEAM_ID *= *//p' ios/App.xcconfig)"
if [ "$mode" != --check ]; then
  printf '%s' "$team" | grep -Eq '^[A-Z0-9]{10}$' || fail "set SPORTSLINE_TEAM_ID in ios/App.xcconfig"
  : "${ASC_KEY_ID:?}" "${ASC_ISSUER_ID:?}" "${ASC_KEY_PATH:?}"
  [ -f "$ASC_KEY_PATH" ] || fail "no key at ASC_KEY_PATH"
  root="$(cd "$(git rev-parse --show-toplevel)" && pwd -P)"
  case "$(cd "$(dirname "$ASC_KEY_PATH")" && pwd -P)/" in "$root"/*) fail "keep the API key outside the repo" ;; esac
  [ -z "$(git status --porcelain)" ] || fail "commit first: a build must match a commit"
fi

altool() { xcrun altool "$@" --api-key "$ASC_KEY_ID" --api-issuer "$ASC_ISSUER_ID" --p8-file-path "$ASC_KEY_PATH"; }
send() {
  shasum -a 256 "$1"
  altool --validate-app "$1"
  altool --upload-package "$1"
}
if [ "$mode" = --send ]; then
  ios/check-app.sh --signed "$sent"
  send "$sent"
  echo "Uploaded $sent. It shows in TestFlight once Apple has processed it."
  exit 0
fi

# The build number: the UTC time to the minute, so it always grows, from CI or from this Mac.
build="$(date -u +%Y%m%d%H%M)"
commit="$(git rev-parse --short HEAD)"
out="target/testflight/$build"
mkdir -p "$out"
echo "Sportsline build $build ($commit)"

# Xcode won't sign with entitlements without a provisioning profile, which --check must not need, and a
# development profile would need a registered iPhone. So: archive unsigned, then sign ad hoc by hand, only so
# the archive carries its entitlements. The export signs it properly.
xcodebuild -quiet -project ios/Sportsline.xcodeproj -scheme Sportsline -configuration Release \
  -destination generic/platform=iOS -derivedDataPath target/xcode -archivePath "$out/Sportsline.xcarchive" archive \
  CURRENT_PROJECT_VERSION="$build" CODE_SIGNING_ALLOWED=NO
codesign --force --sign - --generate-entitlement-der --entitlements ios/Sportsline.entitlements \
  "$out/Sportsline.xcarchive/Products/Applications/Sportsline.app"
ios/check-app.sh "$out/Sportsline.xcarchive/Products/Applications/Sportsline.app"
[ "$mode" = --check ] && { echo "Archived and checked, not signed or sent: $out/Sportsline.xcarchive"; exit 0; }

cat > "$out/export.plist" <<EOP
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>method</key><string>app-store-connect</string>
  <key>destination</key><string>export</string>
  <key>signingStyle</key><string>automatic</string>
  <key>teamID</key><string>$team</string>
  <key>manageAppVersionAndBuildNumber</key><false/>
  <key>testFlightInternalTestingOnly</key><${INTERNAL_ONLY:-true}/>
  <key>uploadSymbols</key><true/>
</dict></plist>
EOP
xcodebuild -exportArchive -archivePath "$out/Sportsline.xcarchive" -exportPath "$out" -exportOptionsPlist "$out/export.plist" \
  -allowProvisioningUpdates -authenticationKeyPath "$ASC_KEY_PATH" -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID"
ipa="$(ls "$out"/*.ipa)"
ios/check-app.sh --signed "$ipa"
[ "$mode" = --package ] && { echo "Signed, not sent: $ipa"; exit 0; }

send "$ipa"
echo "Uploaded build $build ($commit). It shows in TestFlight once Apple has processed it."
