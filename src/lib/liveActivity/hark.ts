/**
 * Hark's Activity API (https://hark.fyi/docs#activity-api), as Live
 * Activities use it (docs/adr/0014): start, update and end one card on the
 * owner's iPhone through their service's secret webhook URL. Every request
 * carries an Idempotency-Key; every answer comes back as a typed result
 * (never a throw), so the caller decides retries and backoff.
 *
 * The webhook URL is a credential: it never appears in a log line, an
 * error message or a stored status. `redact` masks it wherever text might
 * carry it. Pure apart from the injected `fetch`.
 */

/** Hark's own field limits (characters). */
export const LIMITS = { title: 80, status: 60, detail: 240 } as const

export const SYMBOLS = [
  'terminal',
  'code',
  'build',
  'success',
  'warning',
] as const
export type HarkSymbol = (typeof SYMBOLS)[number]

export const STYLES = ['standard', 'ring', 'hero', 'terminal', 'steps'] as const
export type HarkStyle = (typeof STYLES)[number]

/** What a card shows. All but `title` and `status` are optional. */
export interface ActivityContent {
  title: string
  status: string
  detail: string | null
  progress: number | null
  symbol: HarkSymbol
  accentColor: string
  style: HarkStyle
}

export interface StartRequest extends ActivityContent {
  key: string
  replace: boolean
  expiresInSeconds?: number
  staleAfterSeconds?: number
}

export type UpdateRequest = Partial<ActivityContent> & {
  staleAfterSeconds?: number
}

export interface EndRequest {
  status: string
  symbol: HarkSymbol
  detail?: string | null
  progress?: number | null
  accentColor?: string
  dismissAfterSeconds?: number
}

/** A Hark answer, reduced to what the driver acts on. */
export type HarkResult =
  | {
      ok: true
      status: number
      activityId: string | null
      sequence: number | null
      /** Devices the push went to (0: no capable iPhone registered). */
      accepted: number | null
      expiresAt: string | null
      /** 202: an identical request is still processing. */
      pending: boolean
    }
  | {
      ok: false
      /** 0 when the request never got an answer (network, timeout). */
      status: number
      code: string | null
      error: string
      /** The blocking activity, when it's ours (ACTIVE_ACTIVITY_CONFLICT). */
      activityId: string | null
      /** 429: how long Hark asks us to wait. */
      retryAfterMs: number | null
    }

export type FetchLike = (
  input: string,
  init: { method: string; headers: Record<string, string>; body?: string },
) => Promise<Response>

/** Hide a webhook token (`whk_…`) anywhere in `text`. */
export function redact(text: string): string {
  return text
    .replace(/whk_[A-Za-z0-9_-]+/g, 'whk_[redacted]')
    .replace(/(\/hooks\/)(?!whk_\[redacted\])[^/\s?#"']+/g, '$1[redacted]')
}

/** The webhook URL's shape is checked once, so a typo never leaks in logs. */
export function isWebhookUrl(url: string): boolean {
  try {
    const u = new URL(url)
    return u.protocol === 'https:' && /^\/hooks\/[^/]+\/?$/.test(u.pathname)
  } catch {
    return false
  }
}

const TIMEOUT_MS = 10_000

export interface HarkClient {
  start: (body: StartRequest, idempotencyKey: string) => Promise<HarkResult>
  update: (
    idOrKey: string,
    body: UpdateRequest,
    idempotencyKey: string,
  ) => Promise<HarkResult>
  end: (
    idOrKey: string,
    body: EndRequest,
    idempotencyKey: string,
  ) => Promise<HarkResult>
}

export function harkClient(
  webhookUrl: string,
  fetchImpl: FetchLike = (input, init) =>
    fetch(input, { ...init, signal: AbortSignal.timeout(TIMEOUT_MS) }),
): HarkClient {
  const base = webhookUrl.replace(/\/+$/, '')
  const call = async (
    method: 'POST' | 'PATCH',
    path: string,
    body: unknown,
    idempotencyKey: string,
  ): Promise<HarkResult> => {
    let response: Response
    try {
      response = await fetchImpl(`${base}/live-activities${path}`, {
        method,
        headers: {
          'Content-Type': 'application/json',
          'Idempotency-Key': idempotencyKey.slice(0, 200),
        },
        body: JSON.stringify(body),
      })
    } catch (error) {
      return {
        ok: false,
        status: 0,
        code: 'NETWORK',
        error: redact(error instanceof Error ? error.message : String(error)),
        activityId: null,
        retryAfterMs: null,
      }
    }
    const json = (await response.json().catch(() => ({}))) as Record<
      string,
      unknown
    >
    const str = (v: unknown) => (typeof v === 'string' ? v : null)
    const num = (v: unknown) => (typeof v === 'number' ? v : null)
    if (response.ok) {
      return {
        ok: true,
        status: response.status,
        activityId: str(json.activityId),
        sequence: num(json.sequence),
        accepted: num(json.accepted),
        expiresAt: str(json.expiresAt),
        pending: response.status === 202,
      }
    }
    const retryAfter =
      num(json.retryAfterSeconds) ??
      (Number(response.headers.get('Retry-After')) || null)
    return {
      ok: false,
      status: response.status,
      code: str(json.code),
      error: redact(str(json.error) ?? `HTTP ${response.status}`).slice(0, 200),
      activityId: str(json.activityId),
      retryAfterMs: response.status === 429 ? (retryAfter ?? 60) * 1000 : null,
    }
  }
  const at = (idOrKey: string) => `/${encodeURIComponent(idOrKey)}`
  return {
    start: (body, key) => call('POST', '', body, key),
    update: (id, body, key) => call('PATCH', at(id), body, key),
    end: (id, body, key) => call('POST', `${at(id)}/end`, body, key),
  }
}
