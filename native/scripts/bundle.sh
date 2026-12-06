#!/bin/sh
# Builds Sportsline.app: a release build, assembled into native/dist/Sportsline.app with its
# Info.plist and icon, signed. With --install, installs it into /Applications (atomically,
# keeping the old one until the new one starts; Rune's installer, scripts/vendor) and opens it.
#
#   native/scripts/bundle.sh             # native/dist/Sportsline.app
#   native/scripts/bundle.sh --install   # and into /Applications
#
# Signing: SIGN_IDENTITY if set; else "Sportsline Local Signing" when that identity is in the
# keychain (scripts/make-signing-cert.sh --import; CI imports it into SIGN_KEYCHAIN); else ad
# hoc. A Developer ID identity (and notarization) is what a wide distribution needs.
# BUILD_NUMBER (CI: the run number; local builds 0, older than any release) and UPDATE_CHANNEL
# (beta, stable, or none; default: stable on main, else beta) go into the Info.plist.
# Without --install it only builds: nothing outside native/ is written and nothing is opened,
# so CI runs it as is.
set -eu

here="$(cd "$(dirname "$0")/.." && pwd)"
name="Sportsline"
bundle_id="dev.sportsline.mac"
exe="sportsline"
app="$here/dist/$name.app"
local_identity="Sportsline Local Signing"
install=0
for arg in "$@"; do
  case "$arg" in
    --install) install=1 ;;
    -h|--help) sed -n '2,15p' "$0"; exit 0 ;;
    *) echo "bundle.sh: unknown argument $arg" >&2; exit 2 ;;
  esac
done

[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
cd "$here"
cargo build --release --bin "$exe"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# A build number that only grows: BUILD_NUMBER if given, CI's run number, else 0 (a local
# build, which any published release counts as newer).
build="${BUILD_NUMBER:-${GITHUB_RUN_NUMBER:-0}}"
case "$build" in ''|*[!0-9]*) echo "bundle.sh: BUILD_NUMBER must be a number" >&2; exit 2 ;; esac
# The update channel: stable from main, beta from anything else, or none (no updates).
if [ -z "${UPDATE_CHANNEL:-}" ]; then
  branch="${GITHUB_REF_NAME:-$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo)}"
  if [ "$branch" = main ]; then UPDATE_CHANNEL=stable; else UPDATE_CHANNEL=beta; fi
fi
case "$UPDATE_CHANNEL" in beta|stable|none) ;; *) echo "bundle.sh: UPDATE_CHANNEL is beta, stable or none" >&2; exit 2 ;; esac

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "target/release/$exe" "$app/Contents/MacOS/$exe"
cp icon/Sportsline.icns "$app/Contents/Resources/Sportsline.icns"

python3 - "$app/Contents/Info.plist" "$name" "$bundle_id" "$exe" "$version" "$build" "$UPDATE_CHANNEL" <<'EOF'
import plistlib, sys
path, name, bundle_id, exe, version, build, channel = sys.argv[1:]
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
    # The in-app updater's channel (src/update/): which manifest it reads.
    "SportslineUpdateChannel": channel,
}
with open(path, "wb") as f:
    plistlib.dump(plist, f)
EOF
plutil -lint "$app/Contents/Info.plist" >/dev/null

keychain_args=""
[ -n "${SIGN_KEYCHAIN:-}" ] && keychain_args="--keychain $SIGN_KEYCHAIN"
identity="${SIGN_IDENTITY:-}"
if [ -z "$identity" ]; then
  # shellcheck disable=SC2086
  if security find-identity -p codesigning ${SIGN_KEYCHAIN:-} 2>/dev/null | grep -q "\"$local_identity\""; then
    identity="$local_identity"
  else
    identity="-"
    echo "bundle.sh: signing ad hoc (no \"$local_identity\" identity; see scripts/make-signing-cert.sh)"
  fi
fi
# shellcheck disable=SC2086
codesign --force $keychain_args --sign "$identity" --identifier "$bundle_id" "$app"
codesign --verify --strict "$app"
echo "built $app ($version, build $build, $UPDATE_CHANNEL channel)"
codesign -d -r- "$app" 2>&1 | sed -n 's/^.*designated => /signed: /p'

if [ "$install" = 1 ]; then
  python3 "$here/scripts/vendor/mac_app_install.py" \
    --name "$name" --id "$bundle_id" --exe "$exe" --bundle "$app" --applications /Applications
  echo "installed /Applications/$name.app"
fi
