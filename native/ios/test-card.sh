#!/bin/sh
# Tests how the live card reads what the server sends and what it fits where, on this Mac.
set -eu
cd "$(dirname "$0")"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}" xcrun swiftc -swift-version 5 -parse-as-library \
  -o "$tmp/tests" Card/CardState.swift Card/CardLayout.swift Card/Tests.swift
"$tmp/tests" "${1:-../tests/fixtures/live-activity}"
