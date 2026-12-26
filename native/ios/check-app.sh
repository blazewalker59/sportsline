#!/bin/sh
# Checks a built .app or .ipa for what App Store Connect refuses, before it's sent there.
#   ios/check-app.sh Sportsline.app            what's in the bundle
#   ios/check-app.sh --signed Sportsline.ipa   and its distribution signature
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
signed=0; [ "${1:-}" = --signed ] && { signed=1; shift; }
app="${1:?usage: check-app.sh [--signed] APP|IPA}"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
case "$app" in *.ipa) unzip -q "$app" -d "$tmp/ipa"; app="$(ls -d "$tmp"/ipa/Payload/*.app)" ;; esac
bad=0
ok() { echo "ok    $1"; }
no() { echo "FAIL  $1"; bad=1; }
key() { plutil -extract "$1" raw -o - "$app/Info.plist" 2>/dev/null || true; }
want() { v="$(key "$1")"; if printf '%s' "$v" | grep -Eq "^($2)\$"; then ok "$1 = $v"; else no "$1 is '${v}', want $2"; fi; }

want CFBundleIdentifier 'dev\.sportsline\.phone'
want CFBundleShortVersionString '[0-9]+(\.[0-9]+){1,2}'
want CFBundleVersion '[1-9][0-9]*'
want CFBundlePackageType APPL
want MinimumOSVersion '17\.4'
want DTPlatformName iphoneos
want DTSDKName 'iphoneos(2[6-9]|[3-9][0-9])\..*'   # 27 from April 2027
want DTXcode '[0-9]+'
want CFBundleSupportedPlatforms.0 iPhoneOS
want ITSAppUsesNonExemptEncryption false
want CFBundleIconName AppIcon
want CFBundleIcons.CFBundlePrimaryIcon.CFBundleIconName AppIcon
want UIApplicationSceneManifest.UISceneConfigurations.UIWindowSceneSessionRoleApplication.0.UISceneDelegateClassName RuneIosSceneDelegate
want UISupportedInterfaceOrientations.0 UIInterfaceOrientationPortrait
want UIDeviceFamily.0 1
[ -n "$(plutil -extract UILaunchScreen xml1 -o - "$app/Info.plist" 2>/dev/null)" ] && ok UILaunchScreen || no "UILaunchScreen is missing"
[ -z "$(key NSAppTransportSecurity.NSAllowsArbitraryLoads)" ] && ok "no transport-security exception" || no "NSAllowsArbitraryLoads is set"

exe="$app/$(key CFBundleExecutable)"
[ "$(lipo -archs "$exe")" = arm64 ] && ok "arm64 only" || no "architectures: $(lipo -archs "$exe")"
xcrun vtool -show-build "$exe" > "$tmp/build"
grep -q 'platform IOS$' "$tmp/build" && grep -q 'minos 17.4' "$tmp/build" && ok "built for iOS 17.4" || no "wrong platform or minimum in the binary: $(tr -s ' \n' ' ' < "$tmp/build")"
if otool -L "$exe" | tail -n +2 | awk '{print $1}' | grep -Ev '^(/usr/lib/|/System/Library/Frameworks/)' > "$tmp/libs"; then no "links to $(cat "$tmp/libs")"; else ok "links only public system libraries"; fi
[ -f "$app/Assets.car" ] && xcrun assetutil --info "$app/Assets.car" | grep -q '"PixelWidth" : 1024' && ok "1024px icon in Assets.car" || no "no 1024px icon in Assets.car"

# The Mac's sign-in listener has no place in a released iPhone app (docs/design/iphone.md).
if strings -a "$exe" | grep -q 'you can close this tab'; then no "the loopback sign-in listener is in it"; else ok "no loopback sign-in listener"; fi
# It cashes out, sets Lineups and makes roster moves, each off for a phone until its Viewer turns it on
# (docs/design/iphone-cash-out.md, iphone.md "ROSTER"). It never approves an Agent's trade: the list is only read, and
# the linker can set another address right after its own.
# (Release builds fold strings of 16 bytes or fewer into code, where `strings` can't see them: only longer ones prove anything;
# and it stops at a curly apostrophe.)
strings -a "$exe" | sed 's#/v1/trades/api/v1/#/v1/trades /api/v1/#g' > "$tmp/strings"
if grep -q '/v1/trades/' "$tmp/strings"; then no "it can approve a trade"; else ok "can't approve a trade"; fi
grep -q '/cash-out' "$tmp/strings" && grep -q 't save the sale, so it wasn' "$tmp/strings" && ok "cashes out" || no "cash out is missing"
grep -q 'lineup-changes\.json' "$tmp/strings" && ok "sets a Lineup" || no "ROSTER is missing"
# Only a development build stops itself mid-sale, or keeps moves to a server on this Mac.
if grep -Eq 'SPORTSLINE_STOP_AT|A development build only' "$tmp/strings"; then no "development switches are in it"; else ok "no development switches"; fi
grep -q 'No answer from ESPN' "$tmp/strings" && ok "makes roster moves" || no "roster moves are missing"
# Alerts come from the server through Apple (src/phone/alerts.rs), so they need the entitlement for its production service.
grep -q '/api/v1/alerts/phone' "$tmp/strings" && grep -q 'requestAuthorizationWithOptions' "$tmp/strings" && ok "can turn on Alerts" || no "Alerts are missing"
strings -a "$exe" | grep -q '/native/connect/done' && ok "signs in through sportsline.dev" || no "no universal link for sign-in"
codesign -d --entitlements - --xml "$app" 2>/dev/null > "$tmp/ent"
ent() { plutil -extract "$1" raw -o - "$tmp/ent" 2>/dev/null || true; }
[ "$(ent aps-environment)" = production ] && ok "Alerts through Apple's production service" || no "aps-environment is '$(ent aps-environment)', want production"
[ "$(ent 'com\.apple\.developer\.associated-domains.0')" = webcredentials:sportsline.dev ] && ok "associated domain" || no "associated domain missing: sign-in would use the fallback"

# Every "required reason" API the binary calls must be declared.
privacy="$app/PrivacyInfo.xcprivacy"
if [ -f "$privacy" ]; then
  nm -u "$exe" | sed 's/^ *//' | sort -u > "$tmp/undefined"
  declares() { grep -q "NSPrivacyAccessedAPICategory$1" "$privacy"; }
  category() { # name, pattern of symbols
    used="$(grep -Ex "$2" "$tmp/undefined" | tr '\n' ' ' || true)"
    if [ -z "$used" ]; then ok "privacy: $1 not used"
    elif declares "$1"; then ok "privacy: $1 declared ($used)"
    else no "privacy: $1 not declared, but it calls $used"; fi
  }
  category FileTimestamp '_(stat|fstat|fstatat|lstat|getattrlist|getattrlistbulk|fgetattrlist|getattrlistat)|_NSFile(Creation|Modification)Date|_NSURL(ContentModification|Creation)DateKey'
  category SystemBootTime '_mach_absolute_time'
  category DiskSpace '_(statfs|statvfs|fstatfs|fstatvfs)|_NSFileSystem(FreeSize|Size)|_NSURLVolume.*Capacity.*'
  if strings -a "$exe" | grep -Ex 'standardUserDefaults|NSUserDefaults' >/dev/null && ! declares UserDefaults; then no "privacy: UserDefaults used, not declared"; else ok "privacy: UserDefaults"; fi
  if strings -a "$exe" | grep -Ex 'activeInputModes' >/dev/null && ! declares ActiveKeyboards; then no "privacy: ActiveKeyboards used, not declared"; else ok "privacy: ActiveKeyboards"; fi
else no "PrivacyInfo.xcprivacy is missing"; fi

if [ "$signed" = 1 ]; then
  team="$(sed -n 's/^SPORTSLINE_TEAM_ID *= *//p' "$here/App.xcconfig")"
  codesign --verify --strict "$app" && ok "signature is whole" || no "signature"
  codesign -dvv "$app" 2>&1 | grep -q '^Authority=\(Apple Distribution\|iPhone Distribution\)' && ok "Apple Distribution" || no "not signed for distribution"
  [ "$(ent application-identifier)" = "$team.dev.sportsline.phone" ] && ok "application-identifier" || no "application-identifier is '$(ent application-identifier)'"
  [ "$(ent get-task-allow)" != true ] && ok "not debuggable" || no "get-task-allow is on"
  [ -f "$app/embedded.mobileprovision" ] && ok "provisioning profile" || no "no provisioning profile"
fi
[ "$bad" = 0 ] || { echo "Not ready for App Store Connect." >&2; exit 1; }
