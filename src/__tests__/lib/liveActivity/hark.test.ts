import { describe, expect, it } from 'vitest'
import type { FetchLike } from '@/lib/liveActivity/hark'
import { harkClient, isWebhookUrl, redact } from '@/lib/liveActivity/hark'

const HOOK = 'https://hark.fyi/hooks/whk_SECRETtoken123'

function fake(
  status: number,
  body: unknown,
  headers: Record<string, string> = {},
) {
  const calls: Array<{
    url: string
    method: string
    headers: Record<string, string>
    body: unknown
  }> = []
  const fetchImpl: FetchLike = (url, init) => {
    calls.push({
      url,
      method: init.method,
      headers: init.headers,
      body: JSON.parse(init.body ?? 'null'),
    })
    return Promise.resolve(
      new Response(JSON.stringify(body), { status, headers }),
    )
  }
  return { calls, fetchImpl }
}

describe('redact', () => {
  it('hides webhook tokens wherever they appear', () => {
    expect(redact(`POST ${HOOK}/live-activities failed`)).toBe(
      'POST https://hark.fyi/hooks/whk_[redacted]/live-activities failed',
    )
    expect(redact('token whk_abc-DEF_9 leaked')).toBe(
      'token whk_[redacted] leaked',
    )
    expect(redact('https://hark.fyi/hooks/other_shape/x')).toBe(
      'https://hark.fyi/hooks/[redacted]/x',
    )
    expect(redact('nothing secret')).toBe('nothing secret')
  })
})

describe('isWebhookUrl', () => {
  it('takes only an https Hark hook', () => {
    expect(isWebhookUrl(HOOK)).toBe(true)
    expect(isWebhookUrl(`${HOOK}/`)).toBe(true)
    expect(isWebhookUrl('http://hark.fyi/hooks/whk_x')).toBe(false)
    expect(isWebhookUrl('https://hark.fyi/other')).toBe(false)
    expect(isWebhookUrl('not a url')).toBe(false)
  })
})

describe('harkClient', () => {
  it('starts with the payload and an Idempotency-Key', async () => {
    const { calls, fetchImpl } = fake(201, {
      ok: true,
      activityId: 'act_1',
      sequence: 0,
      accepted: 1,
      expiresAt: '2026-12-07T04:00:00.000Z',
    })
    const result = await harkClient(`${HOOK}/`, fetchImpl).start(
      {
        title: 'KC @ DEN',
        status: 'KC 0 – 0 DEN',
        detail: null,
        progress: 0,
        symbol: 'build',
        accentColor: '#E31837',
        style: 'hero',
        key: 'sportsline-u1',
        replace: false,
      },
      'k1',
    )
    expect(calls[0]).toMatchObject({
      url: `${HOOK}/live-activities`,
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'Idempotency-Key': 'k1' },
      body: { title: 'KC @ DEN', key: 'sportsline-u1', replace: false },
    })
    expect(result).toEqual({
      ok: true,
      status: 201,
      activityId: 'act_1',
      sequence: 0,
      accepted: 1,
      expiresAt: '2026-12-07T04:00:00.000Z',
      pending: false,
    })
  })

  it('patches and ends by id', async () => {
    const { calls, fetchImpl } = fake(200, {
      ok: true,
      activityId: 'act_1',
      sequence: 3,
    })
    const client = harkClient(HOOK, fetchImpl)
    await client.update('act_1', { status: 'x' }, 'k2')
    await client.end('act_1', { status: 'Final', symbol: 'success' }, 'k3')
    expect(calls.map((c) => [c.method, c.url])).toEqual([
      ['PATCH', `${HOOK}/live-activities/act_1`],
      ['POST', `${HOOK}/live-activities/act_1/end`],
    ])
  })

  it('reads a conflict’s code and our blocking activity', async () => {
    const { fetchImpl } = fake(409, {
      ok: false,
      error: 'A Live Activity is already active on a target device',
      code: 'ACTIVE_ACTIVITY_CONFLICT',
      activityId: 'act_9',
    })
    const r = await harkClient(HOOK, fetchImpl).start({} as never, 'k')
    expect(r).toMatchObject({
      ok: false,
      status: 409,
      code: 'ACTIVE_ACTIVITY_CONFLICT',
      activityId: 'act_9',
    })
  })

  it('reads 429’s wait from the body or Retry-After', async () => {
    const body = await harkClient(
      HOOK,
      fake(429, { ok: false, retryAfterSeconds: 42 }).fetchImpl,
    ).update('a', {}, 'k')
    expect(body).toMatchObject({ ok: false, retryAfterMs: 42_000 })
    const header = await harkClient(
      HOOK,
      fake(429, {}, { 'Retry-After': '60' }).fetchImpl,
    ).update('a', {}, 'k')
    expect(header).toMatchObject({ ok: false, retryAfterMs: 60_000 })
  })

  it('turns a network failure into a result, with the token redacted', async () => {
    const r = await harkClient(HOOK, () =>
      Promise.reject(new Error(`connect failed to ${HOOK}/live-activities`)),
    ).start({} as never, 'k')
    expect(r).toMatchObject({ ok: false, status: 0, code: 'NETWORK' })
    expect(JSON.stringify(r)).not.toContain('SECRETtoken')
  })

  it('marks 202 as still in flight', async () => {
    const r = await harkClient(HOOK, fake(202, { ok: true }).fetchImpl).update(
      'a',
      { status: 'x' },
      'k',
    )
    expect(r).toMatchObject({ ok: true, pending: true })
  })
})
