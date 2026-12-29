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
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# A build number that only grows: BUILD_NUMBER if given, CI's run number, else 0 (a local
# build, which any published release counts as newer).
build="${BUILD_NUMBER:-${GITHUB_RUN_NUMBER:-0}}"
case "$build" in ''|*[!0-9]*) echo "bundle.sh: BUILD_NUMBER must be a number" >&2; exit 2 ;; esac
# The app says it to the server (api::user_agent).
SPORTSLINE_BUILD="$build" cargo build --release --bin "$exe"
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

# The signing identity, resolved to its certificate's SHA-1 and signed with by hash: a
# self-signed identity is "untrusted" (`find-identity -v` hides it, and codesign may not find
# it by name), yet it signs fine. Looked up in SIGN_KEYCHAIN if set (CI's temporary keychain),
# else the keychain search list (the login keychain, after make-signing-cert.sh --import).
identity_hash() { # name → SHA-1, or nothing
  case "$1" in
    *[!0-9A-Fa-f]*|'') ;;
    *) [ ${#1} = 40 ] && { echo "$1"; return; } ;;
  esac
  if [ -n "${SIGN_KEYCHAIN:-}" ]; then
    security find-identity -p codesigning "$SIGN_KEYCHAIN" 2>/dev/null
  else
    security find-identity -p codesigning 2>/dev/null
  fi | awk -v name="\"$1\"" 'index($0, name) && $2 ~ /^[0-9A-F]{40}$/ { print $2; exit }'
}
if [ "${SIGN_IDENTITY:-}" = "-" ]; then
  identity="-"
elif [ -n "${SIGN_IDENTITY:-}" ]; then
  identity="$(identity_hash "$SIGN_IDENTITY")"
  if [ -z "$identity" ]; then
    echo "bundle.sh: no code-signing identity \"$SIGN_IDENTITY\" in ${SIGN_KEYCHAIN:-the keychain search list}" >&2
    exit 1
  fi
else
  identity="$(identity_hash "$local_identity")"
  if [ -z "$identity" ]; then
    identity="-"
    echo "bundle.sh: signing ad hoc (no \"$local_identity\" identity; see scripts/make-signing-cert.sh)"
  fi
fi
[ "$identity" = "-" ] || echo "bundle.sh: signing with ${SIGN_IDENTITY:-$local_identity} ($identity)"
if [ -n "${SIGN_KEYCHAIN:-}" ] && [ "$identity" != "-" ]; then
  codesign --force --keychain "$SIGN_KEYCHAIN" --sign "$identity" --identifier "$bundle_id" "$app"
else
  codesign --force --sign "$identity" --identifier "$bundle_id" "$app"
fi
codesign --verify --strict "$app"
echo "built $app ($version, build $build, $UPDATE_CHANNEL channel)"
codesign -d -r- "$app" 2>&1 | sed -n 's/^.*designated => /signed: /p'

if [ "$install" = 1 ]; then
  python3 "$here/scripts/vendor/mac_app_install.py" \
    --name "$name" --id "$bundle_id" --exe "$exe" --bundle "$app" --applications /Applications
  echo "installed /Applications/$name.app"
fi
