#!/bin/sh
# Builds Sportsline.app: a release build, assembled into native/dist/Sportsline.app with its
# Info.plist and icon, signed. With --install, installs it into /Applications (atomically,
# keeping the old one until the new one starts; Rune's installer, scripts/vendor) and opens it.
#
#   native/scripts/bundle.sh             # native/dist/Sportsline.app
#   native/scripts/bundle.sh --install   # and into /Applications
#
# SIGN_IDENTITY picks the signing identity (default "-", ad hoc). A Developer ID identity
# (and notarization) is what a distributed build needs; see README "Known gaps".
# Without --install it only builds: nothing outside native/ is written and nothing is opened,
# so CI runs it as is.
set -eu

here="$(cd "$(dirname "$0")/.." && pwd)"
name="Sportsline"
bundle_id="dev.sportsline.mac"
exe="sportsline"
app="$here/dist/$name.app"
install=0
for arg in "$@"; do
  case "$arg" in
    --install) install=1 ;;
    -h|--help) sed -n '2,9p' "$0"; exit 0 ;;
    *) echo "bundle.sh: unknown argument $arg" >&2; exit 2 ;;
  esac
done

[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
cd "$here"
cargo build --release --bin "$exe"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# A build number that only grows: BUILD_NUMBER if given, CI's run number, else commits here.
build="${BUILD_NUMBER:-${GITHUB_RUN_NUMBER:-$(git rev-list --count HEAD 2>/dev/null || echo 1)}}"

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "target/release/$exe" "$app/Contents/MacOS/$exe"
cp icon/Sportsline.icns "$app/Contents/Resources/Sportsline.icns"

python3 - "$app/Contents/Info.plist" "$name" "$bundle_id" "$exe" "$version" "$build" <<'EOF'
import plistlib, sys
path, name, bundle_id, exe, version, build = sys.argv[1:]
plist = {
    "CFBundleName": name,
    "CFBundleDisplayName": name,
    "CFBundleIdentifier": bundle_id,
    "CFBundleExecutable": exe,
    "CFBundleIconFile": "Sportsline",
    "CFBundlePackageType": "APPL",
    "CFBundleShortVersionString": version,
    "CFBundleVersion": build,
    "CFBundleInfoDictionaryVersion": "6.0",
    "CFBundleDevelopmentRegion": "en",
    "LSMinimumSystemVersion": "13.0",
    "LSApplicationCategoryType": "public.app-category.sports",
    "NSHighResolutionCapable": True,
    "NSHumanReadableCopyright": "© 2026 Sportsline",
}
with open(path, "wb") as f:
    plistlib.dump(plist, f)
EOF
plutil -lint "$app/Contents/Info.plist" >/dev/null

codesign --force --sign "${SIGN_IDENTITY:--}" --identifier "$bundle_id" "$app"
codesign --verify --strict "$app"
echo "built $app ($version, build $build)"

if [ "$install" = 1 ]; then
  python3 "$here/scripts/vendor/mac_app_install.py" \
    --name "$name" --id "$bundle_id" --exe "$exe" --bundle "$app" --applications /Applications
  echo "installed /Applications/$name.app"
fi
