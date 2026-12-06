#!/bin/sh
# Makes the Ed25519 key pair updates are signed with (README "Updates"):
#   native/.secrets/update-key   the private key (base64 seed, mode 0600, gitignored): the
#                                NATIVE_UPDATE_KEY secret; never commit or print it
#   native/update-key.pub        the public key, compiled into the app: commit it
#
#   native/scripts/make-update-key.sh           # refuses to replace an existing key
#   native/scripts/make-update-key.sh --force   # rotate: keeps .secrets/update-key.old and
#                                               # lists both public keys (README, rotating)
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
cd "$here"
umask 077
cargo run --quiet --release --bin sportsline-update -- keygen \
  --secret "$here/.secrets/update-key" --public "$here/update-key.pub" "$@"
