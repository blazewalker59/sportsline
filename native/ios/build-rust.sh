#!/bin/sh
# Xcode's build step: builds the iPhone app's binary with cargo and puts it where Xcode expects the
# executable, before Xcode signs the app.
set -e
[ "$ACTION" = clean ] && exit 0
cd "$SRCROOT/.."
# Xcode's settings are for the iPhone's SDK; cargo also builds programs that run on this Mac.
out="$TARGET_BUILD_DIR/$EXECUTABLE_PATH" dsym="$DWARF_DSYM_FOLDER_PATH/$DWARF_DSYM_FILE_NAME"
case "$PLATFORM_NAME" in
  iphoneos) target=aarch64-apple-ios ;;
  iphonesimulator) target=aarch64-apple-ios-sim ;;
  *) echo "error: unknown platform $PLATFORM_NAME" >&2; exit 1 ;;
esac
# Every iPhone build has ROSTER, and all but one for outside testers has cash out (ios/testflight.sh); ios/check-app.sh looks for them.
features=phone,lineup profile=dev dir=debug
[ "$CONFIGURATION" = Release ] && profile=release dir=release
[ "$SPORTSLINE_NO_CASH_OUT" = YES ] || features="$features,cash-out"
[ -n "$SPORTSLINE_FEATURES" ] && features="$features,$SPORTSLINE_FEATURES"
# The simulator reads an app's identity, which its Keychain needs, from a section Xcode's own linker adds.
set --
[ "$PLATFORM_NAME" = iphonesimulator ] && set -- -C "link-arg=-Wl,-sectcreate,__TEXT,__entitlements,$SRCROOT/Simulator.entitlements"
# The live card's part of the app (ios/Bridge): ActivityKit speaks only Swift, so it's a small library cargo links in.
sdk="$(xcrun --sdk "$PLATFORM_NAME" --show-sdk-path)" lib="target/$target/$dir/bridge"
triple="arm64-apple-ios$IPHONEOS_DEPLOYMENT_TARGET" mode=-O
[ "$PLATFORM_NAME" = iphonesimulator ] && triple="$triple-simulator"
[ "$CONFIGURATION" = Debug ] && mode="-Onone -DDEBUG"
mkdir -p "$lib"
xcrun swiftc -swift-version 5 $mode -g -wmo -parse-as-library -module-name Sportsline -target "$triple" -sdk "$sdk" \
  -emit-library -static -o "$lib/libbridge.a" -emit-module-path "$lib/Sportsline.swiftmodule" ios/Bridge/*.swift ios/Card/CardState.swift
# cargo links again only when it's told something else, so the library is named for what it's made of.
named="$lib/bridge-$(cat ios/Bridge/*.swift ios/Card/CardState.swift | shasum -a 256 | cut -c1-16).a"
mv "$lib/libbridge.a" "$named"
find "$lib" -name 'bridge-*.a' ! -path "$named" -delete
set -- "$@" -C "link-arg=-Wl,-force_load,$named" -C "link-arg=-L$sdk/usr/lib/swift" -C "link-arg=-L$(dirname "$(dirname "$(xcrun --find swiftc)")")/lib/swift/$PLATFORM_NAME"
env -i HOME="$HOME" USER="$USER" TMPDIR="${TMPDIR:-/tmp}" PATH="$HOME/.cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin" \
  DEVELOPER_DIR="$DEVELOPER_DIR" IPHONEOS_DEPLOYMENT_TARGET="$IPHONEOS_DEPLOYMENT_TARGET" \
  SPORTSLINE_BUILD="$CURRENT_PROJECT_VERSION" CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_STRIP=none \
  nice -n 15 cargo rustc --locked -j "${CARGO_BUILD_JOBS:-4}" --profile "$profile" --features "$features" \
  --bin sportsline-phone --target "$target" -- "$@"
mkdir -p "$(dirname "$out")"
cp "target/$target/$dir/sportsline-phone" "$out"
if [ "$CONFIGURATION" = Release ]; then
  # Crash reports: the symbols go beside the app, not in it.
  xcrun dsymutil "$out" -o "$dsym"
  xcrun strip -x "$out"
fi
