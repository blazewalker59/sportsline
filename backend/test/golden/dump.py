#!/usr/bin/env python3
# A database as canonical lines, to compare what two runs stored: every table but sqlite's own and
# the native actor tables (_do_*, __*), rows sorted, columns by name, each row as JavaScript's
# JSON.stringify writes it. Sportsline ids are random, so each tm_/pl_/gm_ id is written as the
# Source id it maps to (`team:espn-nba:13`); the change log's global seq becomes each Game's own
# order (nth). Usage: python3 -I dump.py <db> [skip,tables]
import json, re, sqlite3, sys
db = sqlite3.connect(f"file:{sys.argv[1]}?mode=ro", uri=True)
skip = set(filter(None, (sys.argv[2] if len(sys.argv) > 2 else "").split(",")))
ids = {r[3]: f"{r[0]}:{r[1]}:{r[2]}" for r in db.execute("SELECT entity, source, source_id, internal_id FROM source_ids")}
ID = re.compile(r"\b(tm|pl|gm)_[0-9a-f]{20}\b")
def canon(v):
    if isinstance(v, str): return ID.sub(lambda m: ids.get(m.group(0), f"UNMAPPED:{m.group(0)[:2]}"), v)
    if isinstance(v, float) and v.is_integer() and abs(v) < 1e21: return int(v)  # JS prints 3.0 as 3
    return v
def js(v):  # JSON.stringify of one value: compact, non-ASCII kept, as JavaScript writes it
    return json.dumps(v, ensure_ascii=False, separators=(",", ":"))
tables = [r[0] for r in db.execute(r"SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '\_do\_%' ESCAPE '\' AND name NOT LIKE '\_\_%' ESCAPE '\' ORDER BY name")]
for t in tables:
    if t in skip: continue
    cur = db.execute(f'SELECT * FROM "{t}"')
    cols = [c[0] for c in cur.description]
    rows = [dict(zip(cols, r)) for r in cur]
    if t == "timeline_changes":
        nth, out = {}, []
        for r in sorted(rows, key=lambda r: r["seq"]):
            n = nth.get(r["game_id"], 0); nth[r["game_id"]] = n + 1
            r = {k: v for k, v in r.items() if k != "seq"}; r["nth"] = n; out.append(r)
        rows = out
    if t == "error_events":  # a JavaScript stack trace is the runtime's own: compared without it
        for r in rows:
            if r.get("context"):
                c = json.loads(r["context"]); c.pop("stack", None); r["context"] = js(c)
    lines = sorted("{" + ",".join(f"{js(k)}:{js(canon(r[k]))}" for k in sorted(r)) + "}" for r in rows)
    for l in lines: print(f"{t}\t{l}")
