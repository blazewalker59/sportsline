#!/usr/bin/env bash
# `bun run test` (vitest, every core) and `bun run test:model` (tear's model
# run, one core) side by side, as `bun run ci`'s test step. The model's output
# is buffered and printed after vitest's, so the two never interleave. Fails
# if either fails.
set -u
bun run test:model > .model.log 2>&1 &
model=$!
bun run test
tests=$?
wait "$model"
models=$?
cat .model.log
rm -f .model.log
[ "$tests" -eq 0 ] && [ "$models" -eq 0 ]
