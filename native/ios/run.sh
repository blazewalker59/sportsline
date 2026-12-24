#!/bin/sh
# Builds the iPhone app for the simulator, installs it on DEVICE and opens it against URL.
#   URL=http://127.0.0.1:8799 [TOKEN=sl_…] [DEVICE="iPhone 17"] ios/run.sh
# Development only: a debug build, ad-hoc signed, its own bundle id (never the Mac app's), and it
# refuses production. TOKEN skips sign-in and is never stored.
set -e
cd "$(dirname "$0")/.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
ID=dev.sportsline.phone.dev
DEVICE="${DEVICE:-iPhone 17}"
case "$URL" in http://127.0.0.1:*|http://localhost:*) ;; *) echo "URL must be a local server" >&2; exit 2 ;; esac
nice -n 15 cargo build -j "${CARGO_BUILD_JOBS:-4}" --features phone --bin sportsline-phone --target aarch64-apple-ios-sim
APP="target/ios/Sportsline.app"
rm -rf "$APP" && mkdir -p "$APP"
cp target/aarch64-apple-ios-sim/debug/sportsline-phone "$APP/Sportsline"
cp ios/Info.plist "$APP/Info.plist"
codesign --force --sign - "$APP"
xcrun simctl bootstatus "$DEVICE" -b >/dev/null
xcrun simctl terminate "$DEVICE" "$ID" 2>/dev/null || true
xcrun simctl install "$DEVICE" "$APP"
SIMCTL_CHILD_SPORTSLINE_URL="$URL" SIMCTL_CHILD_SPORTSLINE_TOKEN="$TOKEN" xcrun simctl launch "$DEVICE" "$ID"
