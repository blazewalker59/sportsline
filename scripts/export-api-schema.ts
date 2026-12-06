/**
 * Write the `/api/v1` contract as JSON Schema to api/schema/ (docs/adr/0013,
 * docs/api-v1.md), for the native client's types.
 *
 *   bun scripts/export-api-schema.ts   (from the repo root)
 *
 * Run it after changing src/lib/api/schemas.ts or a slice handler's input;
 * a test fails while the committed files are stale.
 */

import { mkdir, readdir, rm, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { apiJsonSchemas } from '../src/lib/api/jsonSchema'

const dir = join(process.cwd(), 'api', 'schema')
await mkdir(dir, { recursive: true })
const files = apiJsonSchemas()
// Drop files for schemas that no longer exist.
for (const name of await readdir(dir)) {
  if (name.endsWith('.json') && !(name.slice(0, -5) in files))
    await rm(join(dir, name))
}
for (const [name, text] of Object.entries(files)) {
  await writeFile(join(dir, `${name}.json`), text)
  console.log(`wrote api/schema/${name}.json`)
}
