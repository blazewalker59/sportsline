/**
 * The sign-up list (docs/adr/0023): whose email may make an account.
 * The one thing the admin screen changes.
 */

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { InlineError } from '@/components/layout/RouteStates'
import { RowsSkeleton } from '@/components/layout/Skeleton'
import { SectionLabel } from '@/components/signal/Section'
import { signUpListQuery } from '@/lib/ops/queries'
import { addSignUp, removeSignUp } from '@/lib/ops/server'

const KEY =
  'key inline-flex h-9 shrink-0 items-center justify-center rounded-control px-3 text-3xs font-bold uppercase'

export function SignUpList() {
  const query = useQuery(signUpListQuery())
  const queryClient = useQueryClient()
  const [email, setEmail] = useState('')
  const change = useMutation({
    mutationFn: ({ add, email: who }: { add: boolean; email: string }) =>
      (add ? addSignUp : removeSignUp)({ data: { email: who } }),
    onSuccess: (list, { add }) => {
      queryClient.setQueryData(signUpListQuery().queryKey, list)
      if (add) setEmail('')
    },
  })
  return (
    <section>
      <SectionLabel title="Sign-up list" index="A2" />
      <div className="rounded-card bg-surface">
        <form
          className="flex items-center gap-2 border-b border-border px-4 py-3"
          onSubmit={(e) => {
            e.preventDefault()
            if (email.trim()) change.mutate({ add: true, email })
          }}
        >
          <input
            type="text"
            inputMode="email"
            autoCapitalize="none"
            autoComplete="off"
            autoCorrect="off"
            spellCheck={false}
            aria-label="Friend’s email"
            placeholder="Friend’s email"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            className="well h-9 min-w-0 flex-1 rounded-control px-3 text-base sm:text-sm"
          />
          <button
            type="submit"
            disabled={change.isPending || !email.trim()}
            className={KEY}
          >
            Add
          </button>
        </form>
        {change.isError && (
          <p role="alert" className="px-4 pt-3 text-sm text-negative">
            {change.error.message}
          </p>
        )}
        {query.isPending ? (
          <RowsSkeleton rows={2} />
        ) : query.data === undefined ? (
          <InlineError
            error={query.error}
            onRetry={() => query.refetch()}
            what="the list"
          />
        ) : query.data.length === 0 ? (
          <p className="px-4 py-3 text-sm text-muted">Nobody</p>
        ) : (
          <ul className="divide-y divide-border">
            {query.data.map((f) => (
              <li key={f.email} className="flex items-center gap-3 px-4 py-2.5">
                <span className="min-w-0 flex-1 truncate text-sm">
                  {f.email}
                </span>
                {f.joined && (
                  <span className="text-3xs text-muted uppercase">Joined</span>
                )}
                <button
                  type="button"
                  aria-label={`Remove ${f.email}`}
                  disabled={change.isPending}
                  onClick={() => change.mutate({ add: false, email: f.email })}
                  className={KEY}
                >
                  Remove
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  )
}
