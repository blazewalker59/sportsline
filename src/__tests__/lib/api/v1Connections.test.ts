/**
 * Connecting Kalshi, ESPN and Sleeper over `/api/v1/connections`
 * (docs/adr/0022), in process on the real migrations, with the three
 * services answering at `fetch`. Two made-up Viewers throughout: whatever
 * one does, the other's accounts stay as they were. Bun only.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { asWritten } from '../../helpers/asWritten'
import { isBun, sqliteDb } from '../../helpers/sqliteDb'
import type * as Db from '@/lib/db'
import type { CloudflareEnv } from '@/lib/db'
import type { serveApiV1 as ServeApiV1 } from '@/lib/api/v1'
import {
  connectionsSchema,
  kalshiPublicKeySchema,
  kalshiSignInSchema,
} from '@/lib/api/schemasExtras'

type Sqlite = Awaited<ReturnType<typeof sqliteDb>>['sqlite']

const state = vi.hoisted(() => ({
  db: null as unknown,
  reports: [] as Array<string>,
}))
vi.mock('@/lib/db', async (original) => ({
  ...(await original<typeof Db>()),
  dbFromD1: () => state.db,
}))
vi.mock('@/lib/ops/errors', () => ({
  reportError: (_env: unknown, scope: string, error: unknown) => {
    state.reports.push(`${scope}: ${String(error)}`)
    return Promise.resolve()
  },
  adminEmails: () => ['owner@example.com'],
}))
vi.mock('@/lib/auth/server', () => ({
  getAuth: () => ({ api: { getSession: () => Promise.resolve(null) } }),
}))

const HOST = 'sportsline.example'
const env = {
  DB: {},
  CANONICAL_HOST: HOST,
  KALSHI_SIGN_IN: 'on',
  KALSHI_ENCRYPTION_KEY: Buffer.alloc(32, 7).toString('base64'),
  ESPN_ENCRYPTION_KEY: Buffer.alloc(32, 5).toString('base64'),
  VIEWER_SYNC: {
    idFromName: (id: string) => id,
    get: () => ({
      hitRate: () => Promise.resolve(0),
      start: () => Promise.resolve(),
    }),
  },
} as unknown as CloudflareEnv

const SWID = '{0D3C2B1A-1111-2222-3333-444455556666}'
const S2 = `AE${'b'.repeat(60)}%2B%2F`
const TOKEN = 'https://api.elections.kalshi.com/v1/oauth/token'
const REVOKE = 'https://api.elections.kalshi.com/v1/oauth/revoke'
const MCP = 'https://api.elections.kalshi.com/mcp'
const API = 'https://api.elections.kalshi.com/trade-api/v2'

interface Sent {
  url: string
  headers: Headers
  body: string
}

describe.skipIf(!isBun)('/api/v1/connections', () => {
  let serveApiV1: typeof ServeApiV1
  let sqlite: Sqlite
  const token: Record<string, string> = {}
  let sent: Array<Sent> = []
  /** What each address answers, by how it starts; the last match wins. */
  let answers: Array<[string, (s: Sent) => Response | Promise<Response>]> = []
  const on = (start: string, answer: (s: Sent) => Response) =>
    answers.push([start, answer])

  const ask = async (
    who: string,
    path: string,
    body?: unknown,
    using = token[who],
  ) => {
    const res = await serveApiV1(
      new Request(`https://${HOST}/api/v1/connections${path}`, {
        method: body === undefined ? 'GET' : 'POST',
        headers: {
          authorization: `Bearer ${using}`,
          'idempotency-key': crypto.randomUUID(),
        },
        body: body === undefined ? undefined : JSON.stringify(body),
      }),
      env,
    )
    const text = await res.text()
    return { status: res.status, text, json: JSON.parse(text) as unknown }
  }
  const all = async (who: string) =>
    connectionsSchema.parse((await ask(who, '')).json)
  const said = (r: { json: unknown }) =>
    (r.json as { error: { message: string } }).error.message

  const mcp = (value: unknown) =>
    Response.json({
      jsonrpc: '2.0',
      id: 1,
      result: { content: [{ type: 'text', text: JSON.stringify(value) }] },
    })
  const tokens = (n: number, more: object = {}) =>
    Response.json({
      access_token: `access-${n}`,
      refresh_token: `refresh-${n}`,
      expires_in: 3600,
      scope: 'read::mcp_portfolio',
      ...more,
    })

  /** The owner's own key, which a signed-in Viewer's markets are read with. */
  async function houseKey() {
    const { seal } = await import('@/lib/kalshi/vault')
    const pair = (await crypto.subtle.generateKey({ name: 'Ed25519' }, true, [
      'sign',
      'verify',
    ])) as CryptoKeyPair
    const der = new Uint8Array(
      await crypto.subtle.exportKey('pkcs8', pair.privateKey),
    )
    const pem = `-----BEGIN PRIVATE KEY-----\n${Buffer.from(der).toString('base64')}\n-----END PRIVATE KEY-----\n`
    const s = await seal(env.KALSHI_ENCRYPTION_KEY, pem, {
      purpose: 'kalshi-read',
      viewerId: 'owner',
    })
    sqlite.run(
      `INSERT INTO kalshi_accounts (viewer_id, key_id, key_type, key_ciphertext, key_iv, scopes, status, connected_at) VALUES ('owner','house-key','ed25519','${s.ciphertext}','${s.iv}','["read"]','ok','')`,
    )
  }

  beforeEach(async () => {
    const opened = await sqliteDb()
    state.db = opened.db
    state.reports = []
    sqlite = opened.sqlite
    for (const u of ['ana', 'ben', 'owner'])
      sqlite.run(
        `INSERT INTO user (id,name,email,email_verified,created_at,updated_at) VALUES ('${u}','V','${u}@example.com',1,0,0)`,
      )
    ;({ serveApiV1 } = await import('@/lib/api/v1'))
    const { createToken } = await import('@/lib/agents/tokens')
    for (const who of ['ana', 'ben'])
      token[who] = (
        await createToken(
          opened.db as never,
          who,
          'iPhone',
          [],
          new Date(),
          'device',
        )
      ).token
    token.agent = (await createToken(opened.db as never, 'ana', 'Agent')).token

    sent = []
    answers = []
    on('https://', () => Response.json({}, { status: 404 }))
    on(`${API}/portfolio/settlements`, () => Response.json({ settlements: [] }))
    on(`${API}/portfolio/positions`, () =>
      Response.json({ market_positions: [] }),
    )
    on(`${API}/portfolio/fills`, () => Response.json({ fills: [] }))
    on(`${API}/historical/fills`, () => Response.json({ fills: [] }))
    on(`${API}/markets`, () => Response.json({ markets: [] }))
    on(`${API}/milestones`, () => Response.json({ milestones: [] }))
    on(MCP, () => mcp({ market_positions: [], truncated: false }))
    on(TOKEN, () => tokens(1))
    on(REVOKE, () => new Response(null, { status: 200 }))
    vi.stubGlobal('fetch', (input: string | URL, init?: RequestInit) => {
      const s: Sent = {
        url: String(input),
        headers: new Headers(init?.headers),
        body: typeof init?.body === 'string' ? init.body : '',
      }
      sent.push(s)
      return Promise.resolve(
        answers
          .filter(([start]) => s.url.startsWith(start))
          .at(-1)![1](s),
      )
    })
  })
  afterEach(() => vi.unstubAllGlobals())

  it('starts with nothing, and how Kalshi can be connected', async () => {
    expect(await all('ana')).toEqual({
      kalshi: null,
      espn: null,
      sleeper: null,
      leagues: [],
      addsLeagues: true,
      reconnects: true,
      kalshiWays: ['sign-in', 'key'],
    })
  })

  it('is the app’s: an Agent can look, and connect nothing', async () => {
    expect((await ask('ana', '', undefined, token.agent)).status).toBe(200)
    for (const path of [
      '/kalshi/key',
      '/kalshi/sign-in',
      '/espn',
      '/sleeper',
      '/leagues',
      '/kalshi/disconnect',
    ])
      expect((await ask('ana', path, {}, token.agent)).status).toBe(403)
  })

  // ─── Kalshi's sign-in ─────────────────────────────────────────────────

  async function begin(who: string) {
    const { url } = kalshiSignInSchema.parse(
      (await ask(who, '/kalshi/sign-in', {})).json,
    )
    return new URL(url)
  }
  const finish = (who: string, page: URL, more: object = {}) =>
    ask(who, '/kalshi/sign-in/finish', {
      code: 'the-code',
      state: page.searchParams.get('state'),
      ...more,
    })

  it('signs in on Kalshi’s page, asking only to read', async () => {
    await houseKey()
    const page = await begin('ana')
    expect(page.origin + page.pathname).toBe(
      'https://kalshi.com/oauth/authorize',
    )
    expect(Object.fromEntries(page.searchParams)).toMatchObject({
      response_type: 'code',
      client_id: `https://${HOST}/native/kalshi/client.json`,
      redirect_uri: `https://${HOST}/native/kalshi/done`,
      scope: 'read::mcp_portfolio',
      code_challenge_method: 'S256',
      resource: MCP,
    })
    on(MCP, () =>
      mcp({
        market_positions: [
          {
            ticker: 'KXNBAGAME-26DEC30AAABBB-AAA',
            position_fp: '10.00',
            market_exposure_dollars: '4.2000',
          },
        ],
        truncated: false,
      }),
    )
    on(`${API}/markets`, () =>
      Response.json({
        markets: [
          {
            ticker: 'KXNBAGAME-26DEC30AAABBB-AAA',
            event_ticker: 'KXNBAGAME-26DEC30AAABBB',
            title: 'A at B',
            yes_sub_title: 'A',
            status: 'active',
          },
        ],
      }),
    )
    const done = await finish('ana', page, {
      iss: 'https://api.elections.kalshi.com',
    })
    expect(done.status).toBe(200)
    expect(connectionsSchema.parse(done.json).kalshi).toMatchObject({
      state: 'ok',
      way: 'sign-in',
      tradeKey: false,
    })
    // The verifier sent is the one the page had the hash of.
    const form = new URLSearchParams(sent.find((s) => s.url === TOKEN)!.body)
    const hash = Buffer.from(
      await crypto.subtle.digest(
        'SHA-256',
        new TextEncoder().encode(form.get('code_verifier')!),
      ),
    ).toString('base64url')
    expect(hash).toBe(page.searchParams.get('code_challenge')!)
    // What they hold is theirs; ben and the owner have nothing new.
    await asWritten(state.db)
    expect(
      sqlite.query('SELECT viewer_id, contracts, cost FROM predictions').all(),
    ).toEqual([{ viewer_id: 'ana', contracts: 10, cost: 4.2 }])
    // The house key read markets, and never anyone's portfolio.
    const signed = sent.filter((s) => s.headers.has('KALSHI-ACCESS-KEY'))
    expect(signed.length).toBeGreaterThan(0)
    expect(signed.every((s) => !s.url.includes('/portfolio/'))).toBe(true)
    expect((await all('ben')).kalshi).toBeNull()
  })

  it('keeps no token in the clear, nor answers with one', async () => {
    await houseKey()
    const page = await begin('ana')
    const pending = JSON.stringify(
      sqlite.query('SELECT * FROM verification').all(),
    )
    expect(pending).not.toContain(page.searchParams.get('state')!)
    const done = await finish('ana', page)
    const kept = JSON.stringify([
      sqlite.query('SELECT * FROM kalshi_accounts').all(),
      sqlite.query('SELECT * FROM api_idempotency').all(),
      state.reports,
      done.text,
    ])
    expect(kept).not.toContain('access-1')
    expect(kept).not.toContain('refresh-1')
    expect(kept).not.toContain('the-code')
  })

  it('won’t finish one that someone else began', async () => {
    await houseKey()
    const anas = await begin('ana')
    // Ben is sent Ana's page and signs in to his own Kalshi there.
    expect((await finish('ben', anas)).status).toBe(400)
    await begin('ben')
    expect((await finish('ben', anas)).status).toBe(400)
    expect(sent.some((s) => s.url === TOKEN)).toBe(false)
    expect((await all('ana')).kalshi).toBeNull()
    expect((await all('ben')).kalshi).toBeNull()
  })

  it('works once, and only for an answer from Kalshi', async () => {
    await houseKey()
    const page = await begin('ana')
    expect(
      (await finish('ana', page, { iss: 'https://elsewhere.example' })).status,
    ).toBe(400)
    expect((await finish('ana', page)).status).toBe(400)
    const again = await begin('ana')
    expect((await finish('ana', again)).status).toBe(200)
    expect((await finish('ana', again)).status).toBe(400)
  })

  it.each([
    ['another shape', () => mcp({ holdings: [] })],
    [
      'a position with no cost',
      () => mcp({ positions: [{ ticker: 'T', position_fp: '1.00' }] }),
    ],
    [
      'a refusal',
      () =>
        Response.json({
          jsonrpc: '2.0',
          id: 1,
          result: {
            isError: true,
            content: [{ type: 'text', text: 'Kalshi API returned HTTP 403' }],
          },
        }),
    ],
  ])('isn’t connected by %s, and gives the sign-in back', async (_, answer) => {
    await houseKey()
    on(MCP, answer)
    const page = await begin('ana')
    const r = await finish('ana', page)
    expect(r.status).toBe(410)
    expect(said(r)).toContain('Connect with a key')
    expect((await all('ana')).kalshi).toBeNull()
    expect(sent.at(-1)!.url).toBe(REVOKE)
  })

  it('refuses a sign-in that could do more than read', async () => {
    await houseKey()
    on(TOKEN, () => tokens(1, { scope: 'read::mcp_portfolio write::trade' }))
    expect((await finish('ana', await begin('ana'))).status).toBe(400)
    expect((await all('ana')).kalshi).toBeNull()
  })

  const age = async (ms: number) => {
    const { openTokens, sealTokens } = await import('@/lib/kalshi/oauth')
    const row = sqlite
      .query("SELECT * FROM kalshi_accounts WHERE viewer_id='ana'")
      .get() as { key_ciphertext: string; key_iv: string }
    const now = await openTokens(env, 'ana', {
      keyType: 'sign-in',
      keyCiphertext: row.key_ciphertext,
      keyIv: row.key_iv,
    })
    const s = await sealTokens(env, 'ana', {
      ...now,
      expiresAt: Date.now() + ms,
    })
    sqlite.run(
      `UPDATE kalshi_accounts SET key_ciphertext='${s.ciphertext}', key_iv='${s.iv}' WHERE viewer_id='ana'`,
    )
  }

  it('replaces a token once, however many ask', async () => {
    await houseKey()
    await finish('ana', await begin('ana'))
    await age(1_000)
    let n = 1
    on(TOKEN, () => tokens(++n))
    const { accessToken } = await import('@/lib/kalshi/oauth')
    const soon = () => new Promise((r) => setTimeout(r, 5))
    const got = await Promise.all(
      Array.from({ length: 5 }, () => accessToken(env, 'ana', soon)),
    )
    expect(new Set(got)).toEqual(new Set(['access-2']))
    expect(n).toBe(2)
    expect(await accessToken(env, 'ben')).toBeNull()
  })

  it('asks for a new sign-in when Kalshi has ended this one', async () => {
    await houseKey()
    await finish('ana', await begin('ana'))
    await age(-1)
    on(TOKEN, () => Response.json({ error: 'invalid_grant' }, { status: 400 }))
    const { syncAccount } = await import('@/lib/kalshi/sync')
    await expect(syncAccount(env, 'ana')).rejects.toThrow('sign-in has ended')
    expect((await all('ana')).kalshi?.state).toBe('reconnect')
    // The same way in puts it right.
    on(TOKEN, () => tokens(9))
    await finish('ana', await begin('ana'))
    expect((await all('ana')).kalshi?.state).toBe('ok')
  })

  it('closes nothing on part of a list', async () => {
    await houseKey()
    await finish('ana', await begin('ana'))
    sqlite.run(
      "INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('ana~T-OLD','ana','T-OLD','single','yes','x',1,1,'open','2026-12-30','2026-12-30')",
    )
    const { syncAccount } = await import('@/lib/kalshi/sync')
    const status = () =>
      (
        sqlite
          .query("SELECT status FROM predictions WHERE id='ana~T-OLD'")
          .get() as {
          status: string
        }
      ).status
    on(MCP, () => mcp({ market_positions: [], truncated: true }))
    await syncAccount(env, 'ana')
    await asWritten(state.db)
    expect(status()).toBe('open')
    on(MCP, () => mcp({ market_positions: [], truncated: false }))
    await syncAccount(env, 'ana')
    await asWritten(state.db)
    expect(status()).toBe('closed')
  })

  it('is offered only at the real address, while it’s on', async () => {
    const { signInOffered, serveKalshiReturn, CLIENT_PATH } =
      await import('@/lib/kalshi/oauth')
    expect(signInOffered({ CANONICAL_HOST: HOST })).toBe(false)
    expect(signInOffered({ KALSHI_SIGN_IN: 'on' })).toBe(false)
    const doc = await serveKalshiReturn(
      new URL(`https://${HOST}${CLIENT_PATH}`),
      env,
    ).json()
    expect(doc).toEqual({
      client_id: `https://${HOST}/native/kalshi/client.json`,
      client_name: 'Sportsline',
      client_uri: `https://${HOST}`,
      redirect_uris: [`https://${HOST}/native/kalshi/done`],
      grant_types: ['authorization_code', 'refresh_token'],
      response_types: ['code'],
      token_endpoint_auth_method: 'none',
      scope: 'read::mcp_portfolio',
    })
    const back = serveKalshiReturn(
      new URL(`https://${HOST}/native/kalshi/done?code=a%26b&state=s&other=1`),
      env,
    )
    expect(back.headers.get('location')).toBe(
      'sportsline://native/kalshi?code=a%26b&state=s',
    )
  })

  // ─── A key pair of ours ───────────────────────────────────────────────

  const keys = (scopes: Array<string>) =>
    on(`${API}/api_keys`, (s) =>
      s.headers.get('KALSHI-ACCESS-KEY') === 'anas-key-id'
        ? Response.json({ api_keys: [{ api_key_id: 'anas-key-id', scopes }] })
        : Response.json({}, { status: 401 }),
    )

  it('gives out only the public half, the same one all day', async () => {
    keys(['read'])
    const { publicKey } = kalshiPublicKeySchema.parse(
      (await ask('ana', '/kalshi/key', {})).json,
    )
    expect(publicKey).toMatch(/^-----BEGIN PUBLIC KEY-----\n/)
    expect(
      kalshiPublicKeySchema.parse((await ask('ana', '/kalshi/key', {})).json),
    ).toEqual({ publicKey })
    expect(
      kalshiPublicKeySchema.parse((await ask('ben', '/kalshi/key', {})).json),
    ).not.toEqual({ publicKey })
    const kept = JSON.stringify([
      sqlite.query('SELECT * FROM verification').all(),
      sqlite.query('SELECT * FROM api_idempotency').all(),
    ])
    expect(kept).not.toContain('PRIVATE KEY')

    // A slip in the ID can be put right without starting again.
    const slip = await ask('ana', '/kalshi/key/finish', { keyId: 'anas-key-i' })
    expect(slip.status).toBe(400)
    expect(said(slip)).toContain('doesn’t know that key ID')
    const r = await ask('ana', '/kalshi/key/finish', { keyId: ' anas-key-id ' })
    expect(connectionsSchema.parse(r.json).kalshi).toMatchObject({
      state: 'ok',
      way: 'key',
    })
    // Its signature opens with the public key they gave Kalshi.
    const asked = sent.filter((s) => s.url === `${API}/api_keys`).at(-1)!
    const spki = Buffer.from(
      publicKey.replace(/-----[^-]+-----|\s/g, ''),
      'base64',
    )
    expect(
      await crypto.subtle.verify(
        { name: 'Ed25519' },
        await crypto.subtle.importKey(
          'spki',
          spki,
          { name: 'Ed25519' },
          false,
          ['verify'],
        ),
        Buffer.from(asked.headers.get('KALSHI-ACCESS-SIGNATURE')!, 'base64'),
        new TextEncoder().encode(
          `${asked.headers.get('KALSHI-ACCESS-TIMESTAMP')}GET/trade-api/v2/api_keys`,
        ),
      ),
    ).toBe(true)
  })

  it('refuses a key that can trade', async () => {
    keys(['read', 'write'])
    await ask('ana', '/kalshi/key', {})
    const r = await ask('ana', '/kalshi/key/finish', { keyId: 'anas-key-id' })
    expect(r.status).toBe(400)
    expect(said(r)).toContain('can trade')
    expect((await all('ana')).kalshi).toBeNull()
  })

  it('needs one begun, and says so when Kalshi is down', async () => {
    const early = await ask('ana', '/kalshi/key/finish', {
      keyId: 'anas-key-id',
    })
    expect(early.status).toBe(410)
    on(`${API}/api_keys`, () => Response.json({}, { status: 400 }))
    await ask('ana', '/kalshi/key', {})
    const r = await ask('ana', '/kalshi/key/finish', { keyId: 'anas-key-id' })
    expect(said(r)).toContain('Couldn’t reach Kalshi')
  })

  it('forgets Kalshi whole, the key that sells too, and only theirs', async () => {
    await houseKey()
    await finish('ana', await begin('ana'))
    for (const who of ['ana', 'ben']) {
      sqlite.run(
        `INSERT INTO kalshi_trade_keys (viewer_id,key_id,key_type,key_ciphertext,key_iv,scopes,max_order_dollars,max_daily_dollars,connected_at) VALUES ('${who}','t','rsa','x','x','[]',1,1,'')`,
      )
      sqlite.run(
        `INSERT INTO predictions (id,viewer_id,market_ticker,kind,side,title,contracts,cost,status,opened_at,updated_at) VALUES ('${who}~p','${who}','T','single','yes','x',1,1,'open','','')`,
      )
      sqlite.run(
        `INSERT INTO trade_proposals (id,viewer_id,token_id,agent_name,market_ticker,market_title,side,action,count,limit_cents,max_cost_dollars,status,created_at,expires_at) VALUES ('${who}-t','${who}','a','A','T','T','yes','buy',1,1,1,'pending','','')`,
      )
    }
    const r = await ask('ana', '/kalshi/disconnect', {})
    expect(connectionsSchema.parse(r.json).kalshi).toBeNull()
    expect(sent.at(-1)!.url).toBe(REVOKE)
    expect(new URLSearchParams(sent.at(-1)!.body).get('token')).toBe(
      'refresh-1',
    )
    const left = (table: string) =>
      sqlite.query(`SELECT viewer_id FROM ${table} ORDER BY 1`).all()
    expect(left('kalshi_accounts')).toEqual([{ viewer_id: 'owner' }])
    expect(left('kalshi_trade_keys')).toEqual([{ viewer_id: 'ben' }])
    expect(left('predictions')).toEqual([{ viewer_id: 'ben' }])
    expect(
      sqlite.query('SELECT id, status FROM trade_proposals ORDER BY id').all(),
    ).toEqual([
      { id: 'ana-t', status: 'rejected' },
      { id: 'ben-t', status: 'pending' },
    ])
  })

  // ─── ESPN ─────────────────────────────────────────────────────────────

  const profile = (...leagues: Array<[number, string]>) =>
    on('https://fan.api.espn.com', () =>
      Response.json({
        preferences: leagues.map(([id, groupName]) => ({
          metaData: {
            entry: {
              gameId: 3,
              seasonId: 2027,
              entryId: 4,
              groups: [{ groupId: id, groupName }],
            },
          },
        })),
      }),
    )

  it('finds the leagues of whoever signed in to ESPN', async () => {
    profile([11, 'Office League'], [12, 'Old Friends'])
    const r = await ask('ana', '/espn', { swid: SWID, espnS2: S2 })
    expect(r.status).toBe(200)
    const now = connectionsSchema.parse(r.json)
    expect(now.espn).toMatchObject({ state: 'ok', movesEnabled: false })
    expect(now.leagues.map((l) => l.name)).toEqual([
      'Office League',
      'Old Friends',
    ])
    expect(sent[0].headers.get('cookie')).toContain(`SWID=${SWID}`)
    const kept = JSON.stringify([
      sqlite.query('SELECT * FROM espn_accounts').all(),
      sqlite.query('SELECT * FROM api_idempotency').all(),
    ])
    expect(kept).not.toContain('bbbbbbbb')
    expect(kept).not.toContain('0D3C2B1A')
    expect((await all('ben')).leagues).toEqual([])
  })

  it('connects with no leagues at all, and says so', async () => {
    profile()
    const now = connectionsSchema.parse(
      (await ask('ana', '/espn', { swid: SWID, espnS2: S2 })).json,
    )
    expect(now.espn?.state).toBe('ok')
    expect(now.leagues).toEqual([])
  })

  it('isn’t connected when ESPN refuses, or doesn’t answer', async () => {
    on('https://fan.api.espn.com', () => new Response('', { status: 401 }))
    const no = await ask('ana', '/espn', { swid: SWID, espnS2: S2 })
    expect(said(no)).toBe('ESPN didn’t accept that sign-in. Sign in again.')
    on('https://fan.api.espn.com', () => new Response('', { status: 400 }))
    const down = await ask('ana', '/espn', { swid: SWID, espnS2: S2 })
    expect(said(down)).toContain('didn’t answer')
    expect((await all('ana')).espn).toBeNull()
  })

  const FAN = 'https://fan.api.espn.com'
  const READS = 'https://lm-api-reads.fantasy.espn.com/apis/v3/games/'
  const LEAGUES = `${READS}ffl/`
  const LINK = 'https://fantasy.espn.com/football/league/join?leagueId=11'
  const refused = () =>
    Response.json(
      { details: [{ type: 'AUTH_LEAGUE_NOT_VISIBLE' }] },
      { status: 401 },
    )
  /** The made-up league 11, as ESPN has it. */
  const office = (owner = SWID) =>
    Response.json({
      settings: { name: 'Office League' },
      teams: [{ id: 4, name: 'Mine', owners: [owner] }],
      schedule: [],
    })

  const OTHER = SWID.replace('0D3C', 'FFFF')
  /** Everything kept for ESPN, as it stands in the database. */
  const stored = () =>
    JSON.stringify([
      sqlite.query('SELECT * FROM espn_accounts').all(),
      sqlite.query('SELECT * FROM fantasy_leagues').all(),
    ])
  const office11 = async () => {
    profile([11, 'Office League'])
    on(READS, () => office())
    await ask('ana', '/espn', { swid: SWID, espnS2: S2 })
    sqlite.run('UPDATE espn_accounts SET moves_enabled = 1')
    sqlite.run('UPDATE fantasy_leagues SET enabled = 0')
  }

  it('signs in again to the same ESPN account and keeps all of it', async () => {
    await office11()
    const before = stored()
    const same = connectionsSchema.parse(
      (await ask('ana', '/espn', { swid: SWID, espnS2: `${S2}2` })).json,
    )
    expect(same.reconnects).toBe(true)
    expect(same.espn?.movesEnabled).toBe(true)
    expect(same.leagues).toMatchObject([
      { name: 'Office League', enabled: false },
    ])
    expect(stored()).not.toBe(before)
  })

  it('loses nothing to a sign-in that fails, or isn’t theirs', async () => {
    await office11()
    const before = stored()
    const again = (swid: string) => ask('ana', '/espn', { swid, espnS2: S2 })
    const unmoved = async (swid: string, words: string) => {
      expect(said(await again(swid))).toContain(words)
      expect(stored()).toBe(before)
    }
    await unmoved(SWID.replace(/[{}]/g, ''), 'hadn’t finished signing you in')
    await unmoved(OTHER, 'different ESPN account, so nothing was changed')
    on(READS, refused)
    await unmoved(SWID, 'didn’t accept that sign-in')
    on(READS, () => new Response('', { status: 400 }))
    await unmoved(SWID, 'didn’t answer')
    on(FAN, () => new Response('', { status: 400 }))
    await unmoved(SWID, 'didn’t answer')
    // No profile, so the league kept here is what's asked for.
    on(FAN, () => new Response('', { status: 404 }))
    on(READS, refused)
    await unmoved(SWID, 'didn’t accept that sign-in')
  })

  it('takes another ESPN account when there’s nothing to lose', async () => {
    profile()
    await ask('ana', '/espn', { swid: SWID, espnS2: S2 })
    sqlite.run('UPDATE espn_accounts SET moves_enabled = 1')
    profile([12, 'Old Friends'])
    const other = connectionsSchema.parse(
      (await ask('ana', '/espn', { swid: OTHER, espnS2: S2 })).json,
    )
    expect(other.espn?.movesEnabled).toBe(false)
    expect(other.leagues.map((l) => l.name)).toEqual(['Old Friends'])
  })

  it('won’t take a visitor’s SWID for the one that goes with espn_s2', async () => {
    // What the app sent when it closed ESPN's page between the two.
    const r = await ask('ana', '/espn', {
      swid: SWID.replace(/[{}]/g, ''),
      espnS2: S2,
    })
    expect(r.status).toBe(400)
    expect(said(r)).toContain('hadn’t finished signing you in')
    expect(sent).toEqual([])
    expect((await all('ana')).espn).toBeNull()
  })

  it('tells no profile at ESPN from no leagues', async () => {
    on(FAN, () => Response.json({ message: 'fan not found' }, { status: 404 }))
    const none = connectionsSchema.parse(
      (await ask('ana', '/espn', { swid: SWID, espnS2: S2 })).json,
    )
    expect(none.espn).toMatchObject({ state: 'ok', profile: 'none' })
    expect(state.reports.join()).toContain('no fan profile')
    profile()
    const empty = connectionsSchema.parse(
      (await ask('ana', '/espn', { swid: SWID, espnS2: S2 })).json,
    )
    expect(empty.espn?.profile).toBe('read')
  })

  it('isn’t connected when the profile answers but the leagues refuse', async () => {
    profile([11, 'Office League'])
    on(READS, refused)
    const no = await ask('ana', '/espn', { swid: SWID, espnS2: S2 })
    expect(said(no)).toBe('ESPN didn’t accept that sign-in. Sign in again.')
    expect(await all('ana')).toMatchObject({ espn: null, leagues: [] })
  })

  it('adds a league by its link once it has been read', async () => {
    expect(said(await ask('ana', '/leagues', { url: LINK }))).toBe(
      'Connect ESPN first.',
    )
    profile()
    await ask('ana', '/espn', { swid: SWID, espnS2: S2 })
    const no = async (words: string, url = LINK) => {
      const r = await ask('ana', '/leagues', { url })
      expect(r.status).toBe(400)
      expect(said(r)).toContain(words)
      // Nothing is left behind, and the account isn't in trouble for it.
      expect(await all('ana')).toMatchObject({
        espn: { state: 'ok' },
        leagues: [],
      })
    }
    await no('isn’t a league’s link', 'https://espn.com/nfl')
    on(LEAGUES, refused)
    await no('a different ESPN account')
    on(LEAGUES, () => Response.json({}, { status: 404 }))
    await no('no such league')
    on(LEAGUES, () => new Response('', { status: 400 }))
    await no('didn’t answer')
    on(LEAGUES, () => office('{SOMEONE-ELSE}'))
    await no('no team in that league')
    await no('no team in that league', `${LINK}&teamId=4`)

    on(LEAGUES, () => office())
    const now = connectionsSchema.parse(
      (await ask('ana', '/leagues', { url: `Join us! ${LINK}` })).json,
    )
    expect(now.leagues).toMatchObject([
      { name: 'Office League', provider: 'espn', enabled: true },
    ])
    expect((await all('ben')).leagues).toEqual([])
    // Switched off, then added again: on, and not twice.
    sqlite.run('UPDATE fantasy_leagues SET enabled = 0')
    await ask('ana', '/leagues', { url: LINK })
    expect((await all('ana')).leagues).toMatchObject([{ enabled: true }])
  })

  it('adds a Sleeper league only with a team of theirs in it', async () => {
    const url = 'https://sleeper.com/leagues/900/team'
    expect(said(await ask('ana', '/leagues', { url }))).toBe(
      'Connect Sleeper first.',
    )
    const api = 'https://api.sleeper.app/v1'
    on(`${api}/user/`, (s) =>
      s.url.endsWith('/hoopfan')
        ? Response.json({ user_id: '77', username: 'hoopfan' })
        : Response.json([]),
    )
    on(`${api}/state/nfl`, () => Response.json({ week: 17, season: '2026' }))
    await ask('ana', '/sleeper', { username: 'hoopfan' })
    on(`${api}/league/900`, () => Response.json(null))
    expect(said(await ask('ana', '/leagues', { url }))).toContain('no such')
    on(`${api}/league/900`, () =>
      Response.json({ league_id: '900', name: 'Dynasty', season: '2026' }),
    )
    let owner = '78'
    on(`${api}/league/900/`, (s) =>
      Response.json(
        s.url.endsWith('/rosters') ? [{ roster_id: 1, owner_id: owner }] : [],
      ),
    )
    expect(said(await ask('ana', '/leagues', { url }))).toContain('no team')
    expect((await all('ana')).leagues).toEqual([])
    owner = '77'
    await ask('ana', '/leagues', { url })
    expect((await all('ana')).leagues).toMatchObject([
      { name: 'Dynasty', provider: 'sleeper' },
    ])
  })

  // ─── Sleeper ──────────────────────────────────────────────────────────

  it('connects Sleeper by username, and disconnects it alone', async () => {
    profile([11, 'Office League'])
    await ask('ana', '/espn', { swid: SWID, espnS2: S2 })
    on('https://api.sleeper.app/v1/user/', (s) =>
      s.url.endsWith('/hoopfan')
        ? Response.json({ user_id: '77', username: 'hoopfan' })
        : Response.json(null),
    )
    const wrong = await ask('ana', '/sleeper', { username: 'hoopfam' })
    expect(said(wrong)).toContain('no user by that name')
    const now = connectionsSchema.parse(
      (await ask('ana', '/sleeper', { username: 'hoopfan' })).json,
    )
    expect(now.sleeper).toMatchObject({ username: 'hoopfan' })
    const after = connectionsSchema.parse(
      (await ask('ana', '/sleeper/disconnect', {})).json,
    )
    expect(after.sleeper).toBeNull()
    expect(after.espn?.state).toBe('ok')
    expect(after.leagues).toHaveLength(1)
    const none = connectionsSchema.parse(
      (await ask('ana', '/espn/disconnect', {})).json,
    )
    expect(none).toMatchObject({ espn: null, leagues: [] })
  })

  it('tells Sleeper being down from a wrong name', async () => {
    on(
      'https://api.sleeper.app/v1/user/',
      () => new Response('', { status: 400 }),
    )
    const r = await ask('ana', '/sleeper', { username: 'hoopfan' })
    expect(said(r)).toContain('didn’t answer')
  })
})
