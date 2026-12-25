#!/bin/sh
# Puts the app on your own iPhone from this Mac, with a free Apple account (docs/ios-release.md).
#   TEAM=<personal team id> PHONE=<device id> ios/device.sh     ids: Xcode's Accounts; xcrun devicectl list devices
# It lasts 7 days, then run it again. No universal link and no push: a free account can't sign those.
set -e
cd "$(dirname "$0")/.."
# Setting a Lineup isn't approved for a phone (docs/design/iphone.md, "ROSTER").
case ",${SPORTSLINE_FEATURES:-},${FEATURES:-}," in *lineup*) echo "device.sh: not with lineup" >&2; exit 2 ;; esac
if grep -Eq '^default *=.*lineup' Cargo.toml || grep -q 'lineup' ios/App.xcconfig ios/Sportsline.xcodeproj/project.pbxproj; then echo "device.sh: lineup is switched on in the project" >&2; exit 2; fi
# Cash out isn't approved for a phone (docs/design/iphone-cash-out.md).
case ",${SPORTSLINE_FEATURES:-},${FEATURES:-}," in *cash-out*) echo "device.sh: not with cash-out" >&2; exit 2 ;; esac
if grep -Eq '^default *=.*(cash-out)' Cargo.toml || grep -q 'cash-out' ios/App.xcconfig ios/Sportsline.xcodeproj/project.pbxproj; then echo "device.sh: cash-out is switched on in the project" >&2; exit 2; fi
: "${TEAM:?}" "${PHONE:?}"
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
# Its own id: an id a free team has used can't be registered by the paid one later.
ID="${ID:-dev.sportsline.phone.personal}"
[ "$ID" != dev.sportsline.phone ] || { echo "never the released app's id" >&2; exit 2; }
# `loopback`: sign-in the way the Mac app does it, which the server already offers.
xcodebuild -quiet -project ios/Sportsline.xcodeproj -scheme Sportsline -configuration Release \
  -destination "id=$PHONE" -derivedDataPath target/xcode-device -allowProvisioningUpdates -allowProvisioningDeviceRegistration build \
  PRODUCT_BUNDLE_IDENTIFIER="$ID" DEVELOPMENT_TEAM="$TEAM" CODE_SIGN_STYLE=Automatic CODE_SIGN_ENTITLEMENTS=Personal.entitlements SPORTSLINE_FEATURES=loopback
app=target/xcode-device/Build/Products/Release-iphoneos/Sportsline.app
if strings -a "$app/Sportsline" | grep -Eq '/cash-out|[Hh]old to sell at|[Hh]old to cash out'; then echo "device.sh: this build can sell; not installing it" >&2; exit 1; fi
xcrun devicectl device install app --device "$PHONE" target/xcode-device/Build/Products/Release-iphoneos/Sportsline.app
