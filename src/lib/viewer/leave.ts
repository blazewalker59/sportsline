/**
 * Leaving this browser: signing out, or once the account is deleted. Its
 * Alerts stop first, or it would go on showing one person's to whoever uses
 * it next.
 */

import { signOutClient } from '@/lib/auth/client'
import { deletePushSubscription } from '@/lib/push/server'

/** This browser's Alerts, off. Never fails, and never holds anyone up. */
async function stopAlertsHere(): Promise<void> {
  const stop = async () => {
    if (!('serviceWorker' in navigator)) return
    const reg = await navigator.serviceWorker.getRegistration('/')
    const sub = await reg?.pushManager.getSubscription()
    if (!sub) return
    // Both: the server's row so nothing is sent, the browser's so it isn't
    // taken up again by the next person.
    await Promise.allSettled([
      deletePushSubscription({ data: { endpoint: sub.endpoint } }),
      sub.unsubscribe(),
    ])
  }
  await Promise.race([
    stop().catch(() => undefined),
    new Promise((r) => setTimeout(r, 4_000)),
  ])
}

export async function signOutHere(): Promise<void> {
  await stopAlertsHere()
  await signOutClient()
}

/** The account is gone: so is everything this browser kept of it. */
export async function forgetHere(): Promise<void> {
  await stopAlertsHere()
  await signOutClient().catch(() => undefined)
  try {
    localStorage.clear()
    sessionStorage.clear()
  } catch {
    // Storage refused (private mode): nothing was kept.
  }
}
