#!/usr/bin/env bash
# The gate's tear model run: the same fixed seeds and budget as
# `tear test <models> --seeds 1..2 --runs 25`, one process per seed side by
# side (a model run keeps about one core busy). Each seed's output is
# buffered and printed in order; fails if either seed fails.
set -u
# Each trial writes its Durable Object and D1 SQLite files under the temp
# dir; on Linux (CI) keep them in memory.
if [ -d /dev/shm ] && [ -w /dev/shm ]; then
  TMPDIR=$(mktemp -d /dev/shm/tear-XXXXXX)
  export TMPDIR
  trap 'rm -rf "$TMPDIR"' EXIT
fi
models=(src/__tests__/model/*.system.ts)
pids=()
for seed in 1 2; do
  bunx tear test "${models[@]}" --seed "$seed" --runs 25 > ".model-$seed.log" 2>&1 &
  pids+=($!)
done
status=0
for i in 0 1; do
  wait "${pids[$i]}" || status=1
  echo "── tear model, seed $((i + 1))"
  cat ".model-$((i + 1)).log"
  rm -f ".model-$((i + 1)).log"
done
exit "$status"
