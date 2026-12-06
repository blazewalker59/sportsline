#!/bin/sh
# Plays the browser + Google for the real /native/connect on the LOCAL dev server
# (docs/api-v1.md, "Try it locally"), so the app's sign-in runs end to end without Google.
# Use as the app's opener:
#
#   SPORTSLINE_OPENER=native/scripts/local-connect.sh cargo run --release   (with SPORTSLINE_URL=http://localhost:3000)
#
# The dev server must run with stand-in Google credentials:
#   CLOUDFLARE_INCLUDE_PROCESS_ENV=true GOOGLE_CLIENT_ID=x GOOGLE_CLIENT_SECRET=x bun run dev
# DENY=1 makes it cancel instead (the server answers error=access_denied).
# Local only: it writes a session row into the local D1 for VIEWER (default u_local).
set -eu
URL="$1"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BASE="$(printf %s "$URL" | sed -E 's#^(https?://[^/]+).*#\1#')"
case "$BASE" in http://localhost:*|http://127.0.0.1:*) ;; *) echo "local-connect: refusing non-local $BASE" >&2; exit 1 ;; esac
JAR="$(mktemp)"; trap 'rm -f "$JAR"' EXIT

# 1. The app's link: the server keeps the request in a cookie and sends us to Google.
LOC=$(curl -s -o /dev/null -c "$JAR" -w '%{redirect_url}' "$URL")
case "$LOC" in https://accounts.google.com/*) ;; *) echo "local-connect: expected Google, got: $LOC" >&2; exit 1 ;; esac

if [ "${DENY:-}" = 1 ]; then
  BACK=$(curl -s -o /dev/null -b "$JAR" -w '%{redirect_url}' "$BASE/native/connect/complete?error=access_denied")
else
  # 2. Stand in for Google: a fresh session for the Viewer, signed like Better Auth's cookie.
  SECRET=$(grep '^BETTER_AUTH_SECRET=' "$ROOT/.dev.vars" | cut -d= -f2- | tr -d '"')
  TOKEN=$(openssl rand -hex 16)
  NOW=$(($(date +%s) * 1000))
  (cd "$ROOT" && bunx wrangler d1 execute sportsline-db --local --command "
    INSERT INTO session (id, expires_at, token, created_at, updated_at, user_id)
    VALUES ('ses_$TOKEN', $((NOW + 86400000)), '$TOKEN', $NOW, $NOW, '${VIEWER:-u_local}');" >/dev/null)
  SIG=$(printf %s "$TOKEN" | openssl dgst -sha256 -hmac "$SECRET" -binary | base64)
  COOKIE=$(python3 -c 'import sys,urllib.parse;print(urllib.parse.quote(sys.argv[1],safe=""))' "$TOKEN.$SIG")
  # 3. Back from "Google": the server mints a device token and redirects to the app.
  BACK=$(curl -s -o /dev/null -b "$JAR" -b "better-auth.session_token=$COOKIE" -w '%{redirect_url}' "$BASE/native/connect/complete")
fi
case "$BACK" in http://127.0.0.1:*/callback\?*) ;; *) echo "local-connect: expected the app's callback, got: $BACK" >&2; exit 1 ;; esac
# 4. The browser follows the redirect to the app's loopback listener.
curl -s "$BACK" | sed 's/<[^>]*>/ /g' | tr -s ' ' >&2
echo >&2
