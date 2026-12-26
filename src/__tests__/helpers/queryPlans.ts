/**
 * How SQLite would run each query a test makes: the plans, without repeats,
 * of the statements containing `text` prepared from now on. For tests that
 * a query uses its index. Bun only.
 */
export function plansOf(sqlite: object, text: string): () => Array<string> {
  const target = sqlite as {
    prepare: (sql: string) => {
      all: (...values: Array<unknown>) => Array<{ detail: string }>
    }
  }
  const prepare = target.prepare
  const seen = new Set<string>()
  target.prepare = (sql) => {
    if (sql.includes(text)) seen.add(sql)
    return prepare(sql)
  }
  return () => [
    ...new Set(
      [...seen].flatMap((sql) =>
        prepare(`EXPLAIN QUERY PLAN ${sql}`)
          .all(...(sql.match(/\?/g) ?? []).map(() => null))
          .map((step) => step.detail),
      ),
    ),
  ]
}
