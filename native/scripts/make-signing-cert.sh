#!/bin/sh
# Makes "Sportsline Local Signing", a self-signed code-signing identity, so every build is
# signed by the same identity: macOS then keeps trusting the Keychain item across updates, and
# the updater can check an update is signed by the same identity as the app it replaces.
# Developer ID + notarization replaces this for distribution (README "Updates").
#
#   native/scripts/make-signing-cert.sh            # into native/.secrets/
#   native/scripts/make-signing-cert.sh --import   # and import it into the login keychain,
#                                                   # so bundle.sh signs local builds with it
#
# Writes (mode 0600, gitignored): signing.p12 (the identity), signing.p12.password, and
# signing.cer (the public certificate). Prints only public facts (the certificate's SHA-1).
# Refuses to replace an existing identity without --force: a new one changes the designated
# requirement, so installed copies would refuse updates signed with it (see README, rotating).
# OUT_DIR overrides the folder.
set -eu

here="$(cd "$(dirname "$0")/.." && pwd)"
out="${OUT_DIR:-$here/.secrets}"
name="Sportsline Local Signing"
import=0
force=0
for arg in "$@"; do
  case "$arg" in
    --import) import=1 ;;
    --force) force=1 ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "make-signing-cert.sh: unknown argument $arg" >&2; exit 2 ;;
  esac
done

umask 077
mkdir -p "$out"
p12="$out/signing.p12"
if [ -e "$p12" ] && [ "$force" != 1 ]; then
  if [ "$import" = 1 ]; then
    echo "using the existing $p12"
  else
    echo "make-signing-cert.sh: $p12 exists (--force replaces it; installed copies then need a manual update)" >&2
    exit 1
  fi
else
  # macOS's own openssl (LibreSSL): its PKCS#12 is what `security import` reads.
  ssl=/usr/bin/openssl
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  cat >"$tmp/req.cnf" <<EOF
[req]
distinguished_name = dn
prompt = no
x509_extensions = ext
[dn]
CN = $name
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
subjectKeyIdentifier = hash
EOF
  "$ssl" req -x509 -newkey rsa:3072 -sha256 -days 3650 -nodes \
    -config "$tmp/req.cnf" -keyout "$tmp/key.pem" -out "$tmp/cert.pem" 2>/dev/null
  "$ssl" rand -base64 24 | tr -d '\n' >"$out/signing.p12.password"
  "$ssl" pkcs12 -export -inkey "$tmp/key.pem" -in "$tmp/cert.pem" -name "$name" \
    -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 \
    -passout file:"$out/signing.p12.password" -out "$p12"
  "$ssl" x509 -in "$tmp/cert.pem" -outform der -out "$out/signing.cer"
  chmod 600 "$p12" "$out/signing.p12.password" "$out/signing.cer"
  echo "made $p12 (\"$name\", 10 years)"
  echo "certificate SHA-1: $("$ssl" x509 -in "$tmp/cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')"
fi

if [ "$import" = 1 ]; then
  kc="$HOME/Library/Keychains/login.keychain-db"
  # Only codesign may use the key without asking.
  if security find-identity -p codesigning "$kc" | grep -q "\"$name\""; then
    echo "\"$name\" is already in the login keychain"
  else
    security import "$p12" -k "$kc" -f pkcs12 -P "$(cat "$out/signing.p12.password")" -T /usr/bin/codesign
  fi
  # Without this, macOS asks "codesign wants to sign using key…" at every build (the -T list
  # alone isn't enough on current macOS). It asks for your login password once, here.
  echo "allowing codesign to use the key without asking (enter your login password):"
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -l "$name" "$kc" >/dev/null
  echo "imported \"$name\" into the login keychain; bundle.sh now signs with it"
fi
