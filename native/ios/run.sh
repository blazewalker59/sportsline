#!/bin/sh
# Builds the iPhone app for the simulator, installs it on DEVICE and opens it against URL.
#   URL=http://127.0.0.1:8799 [TOKEN=sl_…] [DEVICE="iPhone 17"] ios/run.sh
# Development only: a debug build under its own id, and it refuses production. TOKEN skips
# sign-in and is never stored. FEATURES=lineup,cash-out adds ROSTER and cash out, which only the simulator can have.
set -e
cd "$(dirname "$0")/.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
ID=dev.sportsline.phone.dev
DEVICE="${DEVICE:-iPhone 17}"
case "$URL" in http://127.0.0.1:*|http://localhost:*) ;; *) echo "URL must be a local server" >&2; exit 2 ;; esac
xcodebuild -quiet -project ios/Sportsline.xcodeproj -scheme Sportsline -configuration Debug -sdk iphonesimulator \
  -destination "generic/platform=iOS Simulator" -derivedDataPath target/xcode build \
  PRODUCT_BUNDLE_IDENTIFIER="$ID" CODE_SIGN_ENTITLEMENTS= CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= SPORTSLINE_FEATURES="${FEATURES:-}"
xcrun simctl bootstatus "$DEVICE" -b >/dev/null
xcrun simctl terminate "$DEVICE" "$ID" 2>/dev/null || true
xcrun simctl install "$DEVICE" target/xcode/Build/Products/Debug-iphonesimulator/Sportsline.app
SIMCTL_CHILD_SPORTSLINE_URL="$URL" SIMCTL_CHILD_SPORTSLINE_TOKEN="$TOKEN" xcrun simctl launch "$DEVICE" "$ID"
