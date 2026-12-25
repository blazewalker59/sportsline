/**
 * Sending a Lineup change from the web, at most once a tap. It lives
 * outside the screen, so leaving the tab mid-answer loses nothing: one
 * change at a time in a league, held from the tap (before anything is
 * awaited, so a double click is one) until it's known how it came out. An
 * answer that never came is looked up by the change's own id, which the
 * server never sends to ESPN twice. Kept for the browser tab, so a reload
 * finds it again.
 */

import { useEffect, useSyncExternalStore } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { getLineupChange, sendLineupChange } from './server'
import { lineupKey, lineupQuery } from './queries'
import { landsOf, takes, withChange } from './lineupBoard'
import type { QueryClient } from '@tanstack/react-query'
import type { FantasyLineup, LineupChange } from './lineup'
import type { Step } from './lineupBoard'
import type { LandsOn } from './moves'
import { LandingChanged, UserError } from '@/lib/userError'

export interface Kept {
  id: string
  viewerId: string
  leagueId: string
  period: number
  revision: string
  /** The scoring period it was shown to land in. */
  landsOn: number
  moves: Array<Step>
  /** Whoever was picked up. */
  who: string
  sentAt: number
}

export interface Held extends Kept {
  /** checking: no answer that says, so its record is being read. */
  stage: 'saving' | 'checking'
}

/** How the last change came out, until the next is begun. */
export type Over = Kept &
  (
    | { status: 'done' }
    | { status: 'refused'; reason: string }
    /** Nothing was sent: it would land on another day than it was shown to. */
    | { status: 'moved'; lands: LandsOn }
  )

export interface Entry {
  held: Held | null
  over: Over | null
}

const NONE: Entry = { held: null, over: null }
const STORE = 'sportsline.lineup-change:'
/** No record this long after the tap: it was never sent. */
export const NOT_SENT_MS = 2 * 60_000
/** The server's own wait for ESPN is shorter. */
const ANSWER_MS = 45_000
const RESEND_MS = 60_000

const entries = new Map<string, Entry>()
const running = new Set<string>()
const listeners = new Set<() => void>()

const keyOf = (viewerId: string, leagueId: string) => `${viewerId}|${leagueId}`

function read(key: string): Entry {
  const known = entries.get(key)
  if (known) return known
  let held: Held | null = null
  try {
    const raw = sessionStorage.getItem(STORE + key)
    if (raw) held = { ...(JSON.parse(raw) as Kept), stage: 'checking' }
  } catch {
    // None kept, or it can't be read: the server's record still stands.
  }
  const entry = held ? { held, over: null } : NONE
  entries.set(key, entry)
  return entry
}

function write(key: string, entry: Entry) {
  entries.set(key, entry)
  try {
    if (entry.held) {
      const { stage: _, ...kept } = entry.held
      sessionStorage.setItem(STORE + key, JSON.stringify(kept))
    } else sessionStorage.removeItem(STORE + key)
  } catch {
    // Not kept past a reload; the server's record is what stops a second.
  }
  listeners.forEach((l) => l())
}

/** Nothing known in this tab but what it kept: a reload, for tests. */
export function forgetLineupChanges() {
  entries.clear()
  running.clear()
}

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms))

type Verdict =
  | { status: 'done' }
  | { status: 'refused'; reason: string }
  | { status: 'moved'; lands: LandsOn }

/** What a change's record says; null: still not known. */
function recorded(k: Kept, r: LineupChange): Verdict | null {
  if (r.status === 'done') return { status: 'done' }
  if (r.status === 'refused')
    return { status: 'refused', reason: r.reason ?? 'ESPN refused it.' }
  // The Lineup was changed some other way since: the server stops looking.
  if (
    r.status === 'unknown' &&
    r.reason &&
    Date.now() - k.sentAt >= NOT_SENT_MS
  )
    return { status: 'refused', reason: r.reason }
  return null
}

/**
 * Post it. A refusal says nothing was sent, but only of a first try: after
 * one with no answer, only the change's record can say what became of it.
 */
async function post(k: Kept, again: boolean): Promise<Verdict | null> {
  try {
    const answer = await Promise.race([
      sendLineupChange({
        data: {
          leagueId: k.leagueId,
          changeId: k.id,
          period: k.period,
          revision: k.revision,
          landsOn: k.landsOn,
          moves: k.moves,
        },
      }),
      sleep(ANSWER_MS).then(() => null),
    ])
    return answer && recorded(k, answer)
  } catch (error) {
    if (again || !(error instanceof UserError)) return null
    return error instanceof LandingChanged
      ? { status: 'moved', lands: error.landsOn }
      : { status: 'refused', reason: error.message }
  }
}

/** Read its record until it says: after 3 seconds, then every 10. */
async function follow(k: Kept, resend: boolean): Promise<Verdict> {
  for (let looks = 0; ; looks += 1) {
    const age = Date.now() - k.sentAt
    await sleep(looks === 0 ? 3_000 : age < 3 * 60_000 ? 10_000 : 60_000)
    const record = await getLineupChange({
      data: { leagueId: k.leagueId, changeId: k.id },
    }).catch(() => undefined)
    if (record === undefined) continue
    let verdict = record && recorded(k, record)
    if (record === null) {
      const since = Date.now() - k.sentAt
      if (since >= NOT_SENT_MS)
        return { status: 'refused', reason: 'It never reached ESPN.' }
      // It may never have got to the server: once more, under the same id.
      if (resend && since < RESEND_MS) {
        resend = false
        verdict = await post(k, true)
      }
    }
    if (verdict) return verdict
  }
}

async function settle(queryClient: QueryClient, k: Kept, v: Verdict) {
  const key = keyOf(k.viewerId, k.leagueId)
  const queryKey = lineupKey(k.leagueId)
  // A read asked for before this says how things stood before it.
  await queryClient.cancelQueries({ queryKey })
  if (v.status === 'done')
    queryClient.setQueriesData<FantasyLineup | null>({ queryKey }, (b) =>
      b && b.period.period === k.period ? withChange(b, k.moves) : b,
    )
  running.delete(key)
  write(key, { held: null, over: { ...k, ...v } })
  await queryClient.invalidateQueries({ queryKey })
}

/** The Lineup as last read, once any read after the last change is in. */
async function checked(
  queryClient: QueryClient,
  k: Kept,
  shown: number | null,
): Promise<Kept | Verdict> {
  const b = await queryClient
    .fetchQuery({ ...lineupQuery(k.leagueId, shown), staleTime: 2 * 60_000 })
    .catch(() => null)
  // Not known better here: the server checks it all again.
  if (!b || b.period.period !== k.period) return k
  if (!takes(b, k.moves))
    return {
      status: 'refused',
      reason: 'Your lineup changed on ESPN. Check it and try again.',
    }
  const lands = landsOf(b, k.moves)
  if (lands && lands.period !== k.landsOn) return { status: 'moved', lands }
  return { ...k, revision: b.revision }
}

/** Send a change; false if this league already has one on its way. */
export function beginLineupChange(
  queryClient: QueryClient,
  change: Omit<Kept, 'id' | 'sentAt'>,
  /** The Lineup query it was made on. */
  shown: number | null,
): boolean {
  const key = keyOf(change.viewerId, change.leagueId)
  if (read(key).held || running.has(key)) return false
  const kept: Kept = {
    ...change,
    id: crypto.randomUUID(),
    sentAt: Date.now(),
  }
  running.add(key)
  write(key, { held: { ...kept, stage: 'saving' }, over: null })
  void (async () => {
    const ready = await checked(queryClient, kept, shown)
    if ('status' in ready) return settle(queryClient, kept, ready)
    let verdict = await post(ready, false)
    if (!verdict) {
      write(key, { held: { ...ready, stage: 'checking' }, over: null })
      verdict = await follow(ready, true)
    }
    await settle(queryClient, ready, verdict)
  })()
  return true
}

/** The last change's outcome has been seen to. */
export function clearLineupOutcome(viewerId: string, leagueId: string) {
  const key = keyOf(viewerId, leagueId)
  const entry = read(key)
  if (entry.over) write(key, { ...entry, over: null })
}

const subscribe = (l: () => void) => {
  listeners.add(l)
  return () => listeners.delete(l)
}

/** A league's change on its way, and how the last came out. */
export function useLineupChange(viewerId: string, leagueId: string): Entry {
  const queryClient = useQueryClient()
  const key = keyOf(viewerId, leagueId)
  const entry = useSyncExternalStore(
    subscribe,
    () => read(key),
    () => NONE,
  )
  const { held } = entry
  // One from before a reload: only looked up, never sent again.
  useEffect(() => {
    if (!held || running.has(key)) return
    running.add(key)
    void follow(held, false).then((v) => settle(queryClient, held, v))
  }, [held, key, queryClient])
  return entry
}
