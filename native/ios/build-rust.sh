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
features=phone profile=dev dir=debug
[ "$CONFIGURATION" = Release ] && profile=release dir=release
[ -n "$SPORTSLINE_FEATURES" ] && features="$features,$SPORTSLINE_FEATURES"
# Not approved for a phone yet (docs/design/iphone.md, "ROSTER").
case "$PLATFORM_NAME,$features," in iphoneos*,lineup,*) echo "error: lineup is for the simulator only" >&2; exit 1 ;; esac
# Not approved for a phone yet (docs/design/iphone-cash-out.md).
case "$PLATFORM_NAME,$features," in iphoneos*,cash-out,*) echo "error: cash-out is for the simulator only" >&2; exit 1 ;; esac
# The simulator reads an app's identity, which its Keychain needs, from a section Xcode's own linker adds.
set --
[ "$PLATFORM_NAME" = iphonesimulator ] && set -- -C "link-arg=-Wl,-sectcreate,__TEXT,__entitlements,$SRCROOT/Simulator.entitlements"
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
