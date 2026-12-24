#!/bin/sh
# Golden /api/v1 regression: the Blood backend (native slserver, offline: no fixtures, no network)
# answers four request files on a synthetic world exactly as production's TypeScript backend
# answered them, byte for byte, and after the writes (requests-post) the database is identical to
# production's (canonical dump: dump.py).
#
# The expected answers and database were recorded from production's own code (the parity oracle)
# on this same world, then the world's sealed sandbox credentials were replaced by placeholders.
# world.sql.gz is synthetic: one invented Viewer (viewer@example.test) with invented Kalshi,
# Sleeper and ESPN accounts and leagues, over real public game data (NBA/NHL/NFL/MLB/college,
# 2026-12-21/22). token.txt is that world's test API token (valid nowhere else).
#
# Usage: backend/test/golden/run.sh   (Blood 0.0.19 on PATH or BLOOD_HOME; sqlite3; python3)
# world.sql.gz is Python's sqlite3 iterdump (plain SQL: no newer sqlite3 CLI functions), loaded by Python.
set -e
cd "$(dirname "$0")"
G=$PWD
B=$(cd ../.. && pwd)
[ -n "$BLOOD_HOME" ] && export PATH="$BLOOD_HOME:$PATH"
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
(cd "$B" && blood build slserver -o "$W/slserver" > "$W/build.log" 2>&1) || { tail -20 "$W/build.log"; exit 1; }
# The CLI reads the world's token and clock from these paths, relative to where it runs.
mkdir -p "$W/out" "$W/parity/world"
cp token.txt "$W/out/world-token.txt"
cp world.json "$W/parity/world/world.json"
gzip -dc world.sql.gz > "$W/world.sql"
fail=0
for f in requests requests-entities requests-follows requests-post; do
  rm -f "$W/w.db" "$W/w.db-wal" "$W/w.db-shm"
  python3 -I -c "import sqlite3, sys; sqlite3.connect(sys.argv[1]).executescript(open(sys.argv[2]).read())" "$W/w.db" "$W/world.sql"
  (cd "$W" && ./slserver api w.db "$G/$f.jsonl" "" > "$W/$f.got.jsonl" 2> "$W/$f.err") || echo "$f: slserver exited $?"
  [ -s "$W/$f.got.jsonl" ] || { echo "$f: no answers; slserver said:"; tail -15 "$W/$f.err"; }
  python3 -I - "$f" "$G/$f.expected.jsonl" "$W/$f.got.jsonl" <<'PY' || fail=1
import sys
name, want, got = sys.argv[1], open(sys.argv[2]).read().splitlines(), open(sys.argv[3]).read().splitlines()
same = sum(1 for i, w in enumerate(want) if i < len(got) and got[i] == w)
print(f"{name}: {same}/{len(want)} identical" + ("" if len(got) == len(want) else f" (got {len(got)} answers)"))
for i, w in enumerate(want):
    if i >= len(got) or got[i] != w:
        print(f"  first difference at answer {i + 1}:\n    want {w[:240]}\n    got  {(got[i] if i < len(got) else '(none)')[:240]}"); sys.exit(1)
sys.exit(0 if len(got) == len(want) else 1)
PY
done
# After the writes: the database, canonically, as production's was.
sqlite3 "$W/w.db" "PRAGMA wal_checkpoint(TRUNCATE);" > /dev/null
python3 -I dump.py "$W/w.db" schema_migrations > "$W/after.dump"
if gzip -dc requests-post.db-after.dump.gz | cmp -s - "$W/after.dump"; then echo "requests-post database after: identical ($(wc -l < "$W/after.dump" | tr -d ' ') rows)"
else echo "requests-post database after: DIFF"; gzip -dc requests-post.db-after.dump.gz | diff - "$W/after.dump" | head -8 | cut -c1-240; fail=1; fi
[ $fail = 0 ] && echo "GOLDEN: all identical to production" || { echo "GOLDEN: differences"; exit 1; }
