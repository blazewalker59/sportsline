#!/bin/sh
# Builds the Blood Worker: worker/build/{app.wasm,shim.mjs} (what `artery build` does, by hand).
# Needs Blood 0.0.19 on PATH (or BLOOD_HOME) and LLVM's wasm-ld (BLOOD_WASM_LD; Homebrew's lld by default).
set -e
cd "$(dirname "$0")/.."
[ -n "$BLOOD_HOME" ] && export PATH="$BLOOD_HOME:$PATH"
export BLOOD_WASM_LD="${BLOOD_WASM_LD:-/opt/homebrew/opt/lld/bin/wasm-ld}"
mkdir -p worker/build
blood build slworker --target wasm32-unknown-unknown --emit cdylib -o worker/build/app.wasm.tmp "$@"
cmp -s worker/build/app.wasm.tmp worker/build/app.wasm 2>/dev/null && rm worker/build/app.wasm.tmp || mv worker/build/app.wasm.tmp worker/build/app.wasm
cp vendor/artery/js/shim.mjs worker/build/shim.mjs
ls -l worker/build/app.wasm | awk '{print "app.wasm", $5, "bytes"}'
echo "gzip $(gzip -9c worker/build/app.wasm | wc -c | tr -d ' ') bytes"
