/**
 * Run a query over ids in parts (D1 binds at most 100 parameters), all at
 * once: a part costs a trip to D1, tens of ms, however small. Rows come
 * back in the parts' order.
 */
export async function inChunks<T>(
  ids: ReadonlyArray<string>,
  query: (part: Array<string>) => Promise<Array<T>>,
): Promise<Array<T>> {
  const parts: Array<Promise<Array<T>>> = []
  for (let i = 0; i < ids.length; i += 80)
    parts.push(query(ids.slice(i, i + 80)))
  return (await Promise.all(parts)).flat()
}
