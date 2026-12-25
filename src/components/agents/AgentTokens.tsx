/**
 * The Agents page's API tokens (docs/adr/0007): how to connect an agent,
 * making a token (shown once), and the tokens made so far.
 */

import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useState, useSyncExternalStore } from 'react'
import { FIELD, FIELD_LABEL, KEY, WIDE_KEY } from './shared'
import type { ReactNode } from 'react'
import type { ApiTokenRow } from '@/lib/agents/server'
import { timeAgo, useNow } from '@/components/timeline/format'
import { InlineError } from '@/components/layout/RouteStates'
import { RowsSkeleton } from '@/components/layout/Skeleton'
import {
  createApiToken,
  revokeApiToken,
  setMacAppScopes,
} from '@/lib/agents/server'
import { apiTokensQuery, useApiTokens } from '@/lib/agents/queries'
import { SectionLabel } from '@/components/signal/Section'
import { cn } from '@/lib/utils'

const TOKENS_KEY = apiTokensQuery().queryKey

const noSubscription = () => () => {}

/** A token used this recently reads as at work. */
const ACTIVE_MS = 3_600_000

export function Tokens({ tradingReady }: { tradingReady: boolean }) {
  const queryClient = useQueryClient()
  const now = useNow()
  const tokens = useApiTokens()
  const [name, setName] = useState('')
  const [trade, setTrade] = useState(false)
  const [created, setCreated] = useState<string | null>(null)
  const create = useMutation({
    mutationFn: (d: { name: string; trade: boolean }) =>
      createApiToken({ data: d }),
    onSuccess: (r) => {
      setCreated(r.token)
      setName('')
      setTrade(false)
      void queryClient.invalidateQueries({ queryKey: TOKENS_KEY })
    },
  })
  const revoke = useMutation({
    mutationFn: (id: string) => revokeApiToken({ data: { id } }),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: TOKENS_KEY }),
  })
  const allow = useMutation({
    mutationFn: (d: { id: string; trade?: boolean; roster?: boolean }) =>
      setMacAppScopes({ data: d }),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: TOKENS_KEY }),
  })
  // Tokens a Mac app made when it signed in are listed on their own.
  const agentTokens = tokens.data?.filter((t) => t.kind !== 'device')
  const deviceTokens = tokens.data?.filter((t) => t.kind === 'device')
  const endpoint = useSyncExternalStore(
    noSubscription,
    () => `${window.location.origin}/mcp`,
    // The server can't know the address the page was opened at.
    () => '/mcp',
  )

  return (
    <>
      <section className="flex flex-col gap-2 rounded-card bg-surface p-4 text-sm">
        <p className="font-semibold">Connect an agent</p>
        <p className="text-muted">
          Add an MCP server with this URL, sending your token as a header:
        </p>
        <code className="well rounded-control px-3 py-2 font-mono text-xs break-all">
          {endpoint}
        </code>
        <code className="well rounded-control px-3 py-2 font-mono text-xs break-all">
          Authorization: Bearer sl_…
        </code>
      </section>

      {created ? (
        <section
          role="status"
          className="flex flex-col gap-2 rounded-card bg-surface p-4 text-sm"
        >
          <p className="flex items-center gap-2 font-semibold">
            <span className="led led-ink" aria-hidden="true" />
            Your new token
          </p>
          <p className="text-muted">
            Copy it now: it won’t be shown again. Anyone with it can use
            Sportsline as you, so keep it in your agent’s secrets.
          </p>
          <code className="well rounded-control px-3 py-2 font-mono text-xs break-all select-all">
            {created}
          </code>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={() => void navigator.clipboard.writeText(created)}
              className={cn(KEY, 'key-ink')}
            >
              Copy
            </button>
            <button
              type="button"
              onClick={() => setCreated(null)}
              className={KEY}
            >
              Done
            </button>
          </div>
        </section>
      ) : (
        <form
          className="flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault()
            if (name.trim()) create.mutate({ name: name.trim(), trade })
          }}
        >
          <label className={FIELD_LABEL}>
            New token
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              maxLength={60}
              autoComplete="off"
              placeholder="What it’s for, e.g. Grok"
              className={FIELD}
            />
          </label>
          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              checked={trade}
              onChange={(e) => setTrade(e.target.checked)}
              className="mt-0.5 size-4 accent-foreground"
            />
            <span>
              <span className="font-semibold">Can propose Kalshi trades</span>
              <span className="block text-xs text-muted">
                You approve each one here before anything is traded.
                {!tradingReady && ' Connect a trade key below first.'}
              </span>
            </span>
          </label>
          {create.error && (
            <p role="alert" className="text-sm text-negative">
              {create.error.message}
            </p>
          )}
          <button
            type="submit"
            disabled={!name.trim() || create.isPending}
            className={WIDE_KEY}
          >
            {create.isPending ? 'Creating…' : 'Create token'}
          </button>
        </form>
      )}

      <section>
        <SectionLabel title="Your tokens" index="J2">
          {agentTokens?.length || null}
        </SectionLabel>
        {tokens.isPending ? (
          <RowsSkeleton rows={2} label="Loading your tokens" />
        ) : tokens.isError && tokens.data === undefined ? (
          <InlineError
            what="your tokens"
            error={tokens.error}
            onRetry={() => tokens.refetch()}
          />
        ) : !agentTokens?.length ? (
          <p className="well rounded-card px-4 py-5 text-center text-sm text-muted">
            None yet.
          </p>
        ) : (
          <ul className="divide-y divide-border rounded-card bg-surface">
            {agentTokens.map((t) => (
              <TokenRow
                key={t.id}
                token={t}
                now={now}
                revoking={revoke.isPending}
                onRevoke={() => {
                  if (confirm(`Revoke “${t.name}”? Its agent stops working.`))
                    revoke.mutate(t.id)
                }}
              />
            ))}
          </ul>
        )}
      </section>

      {deviceTokens?.length ? (
        <section>
          <SectionLabel title="Mac and iPhone apps" index="J2·M">
            {deviceTokens.length}
          </SectionLabel>
          <p className="mb-2 text-xs text-muted">
            The app reads, and changes your Follows, Reactions and League order.
            Cashing out and roster moves stay off until you switch them on for
            that device here.
          </p>
          <ul className="divide-y divide-border rounded-card bg-surface">
            {deviceTokens.map((t) => (
              <TokenRow
                key={t.id}
                token={t}
                now={now}
                revoking={revoke.isPending}
                onRevoke={() => {
                  if (
                    confirm(
                      `Sign out “${t.name}”? The app stops working there until you sign in again.`,
                    )
                  )
                    revoke.mutate(t.id)
                }}
              >
                <MacAppScopes
                  token={t}
                  busy={allow.isPending}
                  onChange={(change) => allow.mutate({ id: t.id, ...change })}
                />
              </TokenRow>
            ))}
          </ul>
          {allow.error && (
            <p role="alert" className="mt-2 text-sm text-negative">
              {allow.error.message}
            </p>
          )}
        </section>
      ) : null}
    </>
  )
}

/** What an app may do beyond reading: each switched on per device. */
function MacAppScopes({
  token: t,
  busy,
  onChange,
}: {
  token: ApiTokenRow
  busy: boolean
  onChange: (change: { trade?: boolean; roster?: boolean }) => void
}) {
  const options = [
    {
      scope: 'trade' as const,
      label: 'Can cash out',
      note: 'Sell Predictions and approve Agents’ trades, with your trade key.',
    },
    {
      scope: 'roster' as const,
      label: 'Can make roster moves',
      note: 'Add, claim and drop Players in your ESPN leagues.',
    },
  ]
  return (
    <span className="mt-2 flex flex-col gap-1.5">
      {options.map((o) => (
        <label key={o.scope} className="flex items-start gap-2 text-xs">
          <input
            type="checkbox"
            checked={t.scopes.includes(o.scope)}
            disabled={busy}
            onChange={(e) => {
              const on = e.target.checked
              if (
                on &&
                !confirm(
                  `Let “${t.name}” ${o.scope === 'trade' ? 'cash out Predictions and approve trades' : 'make roster moves'}? You can switch it off here at any time.`,
                )
              )
                return
              onChange({ [o.scope]: on })
            }}
            className="mt-0.5 size-4 accent-foreground"
          />
          <span>
            <span className="font-semibold">{o.label}</span>
            <span className="block text-muted">{o.note}</span>
          </span>
        </label>
      ))}
    </span>
  )
}

function TokenRow({
  token: t,
  now,
  revoking,
  onRevoke,
  children,
}: {
  token: ApiTokenRow
  now: number | null
  revoking: boolean
  onRevoke: () => void
  children?: ReactNode
}) {
  // Lit while it's at work (used in the last hour).
  const active =
    now !== null &&
    t.lastUsedAt !== null &&
    now - Date.parse(t.lastUsedAt) < ACTIVE_MS
  return (
    <li className="flex items-center gap-3 px-4 py-3 text-sm">
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-2">
          <span className="truncate font-semibold">{t.name}</span>
          {t.kind === 'device' && (
            <span className="well shrink-0 rounded-[5px] px-1.5 py-0.5 text-3xs uppercase">
              App
            </span>
          )}
          {t.kind !== 'device' && t.scopes.includes('trade') && (
            <span className="well shrink-0 rounded-[5px] px-1.5 py-0.5 text-3xs uppercase">
              Can trade
            </span>
          )}
        </span>
        <span className="block truncate text-3xs text-muted uppercase">
          <span className="font-mono normal-case">{t.prefix}…</span> ·{' '}
          {t.lastUsedAt ? `used ${timeAgo(t.lastUsedAt, now)}` : 'never used'}
        </span>
        {children}
      </span>
      <span aria-hidden="true" className={cn('led', !active && 'led-off')} />
      <button
        type="button"
        disabled={revoking}
        onClick={onRevoke}
        className={cn(KEY, 'text-muted')}
      >
        Revoke
      </button>
    </li>
  )
}
