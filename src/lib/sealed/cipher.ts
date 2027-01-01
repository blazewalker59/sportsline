/**
 * What people's rows are sealed with (docs/adr/0028). Synchronous, so a
 * read of hundreds of rows doesn't wait on hundreds of promises. Pure.
 *
 * Two kinds of value:
 *
 * - **Sealed** (`s1.`): AES-256-GCM with a fresh IV. The same value never
 *   looks the same twice, and it opens only for its person, table, column
 *   and row.
 * - **A match** (`m1.`): for ids a query has to look up. Its IV comes from
 *   the value, so one person's same id always looks the same, and nobody
 *   else's does. It opens only for its person and kind of id.
 */

import {
  createCipheriv,
  createDecipheriv,
  createHash,
  createHmac,
  randomBytes,
} from 'node:crypto'

const SEALED = 's1.'
const MATCH = 'm1.'
const IV = 12
const TAG = 16
/** Lengths are rounded up to this, so "yes" and "no" are as long. */
const BLOCK = 32

export const isSealed = (v: unknown): v is string =>
  typeof v === 'string' && v.startsWith(SEALED)
export const isMatch = (v: unknown): v is string =>
  typeof v === 'string' && v.startsWith(MATCH)

export const newKey = (): Buffer => randomBytes(32)

/** A 32-byte secret from its base64. */
export function secretKey(base64: string): Buffer {
  const raw = Buffer.from(base64, 'base64')
  if (raw.length !== 32)
    throw new Error('ROW_ENCRYPTION_KEY must be 32 bytes, base64')
  return raw
}

/** Which secret wrapped a key: says nothing about the secret itself. */
export const keyId = (secret: Buffer): string =>
  createHash('sha256').update('kid').update(secret).digest('hex').slice(0, 12)

function encrypt(key: Buffer, iv: Buffer, text: string, aad: string): string {
  const cipher = createCipheriv('aes-256-gcm', key, iv)
  cipher.setAAD(Buffer.from(aad))
  return Buffer.concat([
    iv,
    cipher.update(text, 'utf8'),
    cipher.final(),
    cipher.getAuthTag(),
  ]).toString('base64url')
}

function decrypt(key: Buffer, value: string, aad: string): string {
  const raw = Buffer.from(value, 'base64url')
  if (raw.length < IV + TAG) throw new Error('Not a sealed value')
  const decipher = createDecipheriv('aes-256-gcm', key, raw.subarray(0, IV))
  decipher.setAAD(Buffer.from(aad))
  decipher.setAuthTag(raw.subarray(raw.length - TAG))
  return (
    decipher.update(raw.subarray(IV, raw.length - TAG), undefined, 'utf8') +
    decipher.final('utf8')
  )
}

/** Trailing spaces, which JSON ignores. */
function padded(json: string): string {
  const over = Buffer.byteLength(json) % BLOCK
  return over === 0 ? json : json + ' '.repeat(BLOCK - over)
}

/** A person's data key wrapped by the Worker's secret, and back. */
export const wrapKey = (secret: Buffer, owner: string, key: Buffer): string =>
  encrypt(secret, randomBytes(IV), key.toString('base64'), `key|${owner}`)
export const unwrapKey = (secret: Buffer, owner: string, v: string): Buffer =>
  Buffer.from(decrypt(secret, v, `key|${owner}`), 'base64')

/** Matches remembered per person: a sync asks for the same ones each pass. */
const REMEMBERED = 10_000

/** One person's keys, from their data key. */
export class Keys {
  private readonly seals: Buffer
  private readonly matches: Buffer
  private readonly ivs: Buffer
  private readonly known = new Map<string, string>()

  constructor(
    private readonly owner: string,
    dataKey: Buffer,
  ) {
    const derive = (use: string) =>
      createHmac('sha256', dataKey).update(use).digest()
    this.seals = derive('seal')
    this.matches = derive('match')
    this.ivs = derive('match-iv')
  }

  /** `place`: the table, column and row it may be opened in. */
  seal(value: unknown, place: string): string {
    return (
      SEALED +
      encrypt(
        this.seals,
        randomBytes(IV),
        padded(JSON.stringify(value)),
        `${this.owner}|${place}`,
      )
    )
  }

  open(value: string, place: string): unknown {
    return JSON.parse(
      decrypt(this.seals, value.slice(SEALED.length), `${this.owner}|${place}`),
    )
  }

  match(value: string, kind: string): string {
    const name = `${kind}|${value}`
    const had = this.known.get(name)
    if (had) return had
    const iv = createHmac('sha256', this.ivs)
      .update(name)
      .digest()
      .subarray(0, IV)
    const out =
      MATCH +
      encrypt(
        this.matches,
        iv,
        padded(JSON.stringify(value)),
        `${this.owner}|${kind}`,
      )
    this.remember(name, out)
    return out
  }

  openMatch(value: string, kind: string): string {
    const name = `${kind}|${value}`
    const had = this.known.get(name)
    if (had) return had
    const out = JSON.parse(
      decrypt(this.matches, value.slice(MATCH.length), `${this.owner}|${kind}`),
    ) as string
    this.remember(name, out)
    return out
  }

  private remember(name: string, value: string) {
    if (this.known.size >= REMEMBERED) this.known.clear()
    this.known.set(name, value)
  }
}
