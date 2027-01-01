# The Record is kept in parts

Once somebody's rows are sealed (docs/adr/0028), reading their Record meant opening about a dozen values for every Prediction they ever made, each its own decryption. In production that was 243 ms of the Worker's time for about 400 Predictions, and it grew with every one. D1 was about 5 ms of it.

## What's kept

Settled Predictions hardly ever change, so the Record's view of them is kept many to a row, in `record_parts`: up to 400 entries as compressed JSON, sealed as one value. `record_entries` says which part each Prediction is in. It holds ids, which 0028 already hides, and a number.

A read takes two trips: every part, and the rows that are in none, in one transaction; then the results of markets still undecided. A later part stands over an earlier one, and a Prediction's own row over both. The Record, its summary and the API's answers are built from the same entries as before, so every range, time zone and figure is the same.

Totals weren't kept instead: ranges roll, people choose their own, and days depend on the time zone.

## Staying right

Writers don't know about any of this. Triggers in `drizzle/0056_record_parts.sql` do it:

- A Prediction or one of its Legs changes: it leaves its part, and is read from its own row until it's kept again.
- A Prediction is deleted: all that person's parts go. Nothing deleted stays in one.
- A market's result is corrected after it had one: everybody's parts go, as which hold it can't be told. This is rare.

At the end of a sync, once 20 settled ones are in no part, up to 400 are put in one. They're marked first, and the part is only written if every mark is still there, so a change in between means nothing is kept and the next sync tries again. If keeping fails, it's reported and the Record is read row by row.

Both tables are copies. Emptying them, `record_entries` first, loses nothing.

**A column added to the Record** has to be added to the kept entry and to the trigger, in a migration that also empties both tables.

## What it costs

Cloudflare's local runtime, made-up people, median of 31, in milliseconds.

| Read | Predictions | Plain, before | Plain, now | Sealed, before | Sealed, now |
| --- | --- | --- | --- | --- | --- |
| Record | 396 | 47 | 6 | 147 | 9 |
| Record | 1,980 | 112 | 30 | 594 | 25 |
| Summary | 396 | 33 | 14 | 147 | 24 |
| Summary | 1,980 | 125 | 82 | 519 | 49 |

Two trips to D1 rather than three. It still grows with history, but 15 to 28 times more slowly once sealed: what's left is unpacking the JSON, adding it up and sending it. Four hundred Predictions take about 43 KB.

Not measured: production.
