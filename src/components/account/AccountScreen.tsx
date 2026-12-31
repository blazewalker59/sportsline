/**
 * Your account: who's signed in, and deleting it all (docs/adr/0024).
 */

import { useMutation } from '@tanstack/react-query'
import { useState } from 'react'
import { AppHeader } from '@/components/layout/AppHeader'
import { LegalLinks } from '@/components/layout/LegalLinks'
import { forgetHere } from '@/lib/viewer/leave'
import { isSignInRequired } from '@/lib/userError'
import { deleteMyAccount } from '@/lib/viewer/server'
import { useViewer } from '@/lib/viewer/useViewer'

export function AccountScreen() {
  const viewer = useViewer().data?.viewer
  return (
    <div className="mx-auto max-w-xl px-4 pb-16">
      <AppHeader />
      <h1 className="mb-4 text-xl font-bold tracking-tight">Your account</h1>
      {viewer && (
        <div className="flex flex-col gap-6">
          <div className="rounded-card bg-surface p-4 text-sm">
            <p className="font-semibold">{viewer.name}</p>
            <p className="text-muted">{viewer.email}</p>
          </div>
          <DeleteAccount />
          <LegalLinks />
        </div>
      )}
    </div>
  )
}

function DeleteAccount() {
  const [asking, setAsking] = useState(false)
  const remove = useMutation({
    mutationFn: async () => {
      await deleteMyAccount({ data: { confirm: 'delete' } }).catch(
        (error: unknown) => {
          // Signed out by now: the try before this one had worked.
          if (!isSignInRequired(error)) throw error
        },
      )
      await forgetHere()
      // A fresh page, so nothing of theirs is left in this one either.
      window.location.replace('/?error=account_deleted')
    },
  })
  if (!asking)
    return (
      <button
        type="button"
        onClick={() => setAsking(true)}
        className="key h-11 rounded-control px-4 text-3xs font-bold uppercase"
      >
        Delete my account
      </button>
    )
  return (
    <section
      aria-labelledby="delete-title"
      className="rounded-card bg-surface p-4 text-sm"
    >
      <h2 id="delete-title" className="mb-2 text-base font-bold">
        Delete your account?
      </h2>
      <p className="mb-3 text-muted">
        This removes everything Sportsline has about you: your sign-ins, your
        Kalshi, ESPN and Sleeper connections, your predictions, fantasy leagues,
        follows, reactions and alerts. It can’t be undone.
      </p>
      <p className="mb-3 text-muted">
        Nothing changes at Kalshi, ESPN or Sleeper. Your positions, teams and
        accounts there stay exactly as they are.
      </p>
      <p className="mb-4 text-muted">
        To come back, you’d need to be added to the list again.
      </p>
      {remove.isError && (
        <p role="alert" className="mb-3 font-semibold">
          We couldn’t tell if that went through. Try again.
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          disabled={remove.isPending || remove.isSuccess}
          onClick={() => remove.mutate()}
          className="key h-11 rounded-control px-4 text-3xs font-bold text-negative uppercase disabled:opacity-60"
        >
          {remove.isPending ? 'Deleting…' : 'Delete my account'}
        </button>
        <button
          type="button"
          disabled={remove.isPending || remove.isSuccess}
          onClick={() => setAsking(false)}
          className="key h-11 rounded-control px-4 text-3xs font-bold uppercase disabled:opacity-60"
        >
          Keep it
        </button>
      </div>
    </section>
  )
}
